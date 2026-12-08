//! Direct gestures and bounded adjustment of the last committed operation.
use super::*;
use oxy_core::geometry::proportional::{Falloff, MAX_RADIUS, MIN_RADIUS, Reach};
use oxy_render::collider_debug::project;

/// Asks for the larger copy of the texture an operation needs.
const LAST_OPERATION: &str = "Última operação · ";
const ALLOW_EXPANSION: &str =
    "Autorize a cópia ampliada da textura nas propriedades ou pressione Esc.";

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Direction {
    #[default]
    Normal,
    X,
    Y,
    Z,
    Vector,
}
pub(super) struct LastOperation {
    pub(super) command: u64,
    scene: Id,
    pub(super) source: Preview,
}
impl Preview {
    pub(super) fn icon(&self) -> crate::icons::Icon {
        use crate::icons::Icon;
        match self.operation {
            Operation::Transform(Gizmo::Move) => Icon::Move,
            Operation::Transform(Gizmo::Rotate) => Icon::Rotate,
            Operation::Transform(Gizmo::Scale) => Icon::Scale,
            Operation::Delete | Operation::Triangulate | Operation::SwapDiagonal => Icon::Face,
            Operation::Extrude => Icon::Extrude,
            Operation::Inset => Icon::Inset,
            Operation::Create => Icon::Create,
            Operation::Flip => Icon::Flip,
            Operation::Loop => Icon::Loop,
            Operation::Knife => Icon::Knife,
            Operation::Bevel => Icon::Bevel,
            Operation::Merge(_) | Operation::MergeDistance => Icon::Vertex,
            Operation::Dissolve => Icon::Edge,
            Operation::DuplicateFaces => Icon::Face,
            Operation::Mirror => Icon::Flip,
            Operation::Solidify => Icon::Extrude,
        }
    }
    pub(super) fn title(&self) -> &'static str {
        match self.operation {
            Operation::Transform(Gizmo::Move) => "Mover componentes",
            Operation::Transform(Gizmo::Rotate) => "Girar componentes",
            Operation::Transform(Gizmo::Scale) => "Escalar componentes",
            Operation::Delete => "Excluir componentes",
            Operation::Triangulate => "Triangular faces",
            Operation::SwapDiagonal => "Trocar diagonal",
            Operation::Extrude => "Extrudir",
            Operation::Inset => "Borda interna",
            Operation::Create => "Criar face ou aresta",
            Operation::Flip => "Inverter orientação",
            Operation::Loop => "Corte em loop",
            Operation::Knife => "Bisturi",
            Operation::Bevel => "Arredondar",
            Operation::Merge(_) => "Mesclar vértices",
            Operation::MergeDistance => "Mesclar por distância",
            Operation::Dissolve => "Dissolver",
            Operation::DuplicateFaces => "Duplicar faces",
            Operation::Mirror => "Espelhar geometria",
            Operation::Solidify => "Dar espessura",
        }
    }
    /// Operations whose card opens on a preview and keeps it until Aplicar, Enter or Cancelar:
    /// an edited field does not apply them by itself. Adjusting one already applied, as the
    /// last operation, applies at the end of each edit like the others.
    pub(super) fn waits_for_apply(&self) -> bool {
        self.amendment.is_none()
            && matches!(
                self.operation,
                Operation::MergeDistance | Operation::Mirror | Operation::Solidify
            )
    }
    /// A weld by distance that found nothing to weld: applying it would change nothing.
    fn welds_nothing(&self) -> bool {
        self.operation == Operation::MergeDistance
            && self.error.is_none()
            && self.merged.is_none_or(|(_, removed)| removed == 0)
    }
    /// Why such a card cannot be applied as it stands. It stays open: another value may do.
    /// A refused Arredondar is one too, though it applies at the end of each gesture.
    pub(super) fn blocked(&self) -> Option<String> {
        if self.holds_refusal() {
            return self.error.clone();
        }
        if !self.waits_for_apply() {
            return None;
        }
        self.error.clone().or_else(|| {
            self.welds_nothing().then(|| {
                "Nenhum vértice está mais perto de outro que a distância. Aumente a distância ou cancele."
                    .to_owned()
            })
        })
    }
    /// The texture has no room for the new faces, and the person did not allow a larger copy.
    fn waits_for_space(&self) -> bool {
        self.needs_space && !self.allow_expansion
    }
    pub(super) fn neutral(&self) -> bool {
        match self.operation {
            Operation::Transform(Gizmo::Scale) => self.values == [1.; 3],
            Operation::Transform(_) => self.values == [0.; 3],
            Operation::Bevel => self.values[0] == 0.,
            Operation::Extrude => self.inner_size == 100. && self.displacement(None) == Vec3::ZERO,
            Operation::Inset => self.inner_size == 100.,
            _ => false,
        }
    }
    /// A local displacement, evaluated afresh from the immutable source. World
    /// normals use inverse-transpose, including reflected/nonuniform transforms.
    pub(super) fn displacement(&self, face: Option<u32>) -> Vec3 {
        self.displacement_with_values(face, self.values)
    }
    fn displacement_with_values(&self, face: Option<u32>, values: [f32; 3]) -> Vec3 {
        if self.operation == Operation::Inset {
            return Vec3::ZERO;
        }
        if self.direction == Direction::Vector {
            let v = Vec3::from(values);
            return if self.global {
                self.world.inverse().transform_vector3(v)
            } else {
                v
            };
        }
        let local = match self.direction {
            Direction::Normal => {
                let prepared = self.source.prepared();
                let n = if let Some(face) = face {
                    prepared
                        .faces
                        .get(&face)
                        .map_or(Vec3::ZERO, |&i| prepared.face_normals[i])
                } else {
                    self.selection
                        .ids
                        .iter()
                        .filter_map(|id| prepared.faces.get(id))
                        .map(|&i| prepared.face_normals[i])
                        .sum::<Vec3>()
                };
                if n.length_squared() > 1e-10 {
                    n.normalize()
                } else {
                    Vec3::Y
                }
            }
            Direction::X => Vec3::X,
            Direction::Y => Vec3::Y,
            Direction::Z => Vec3::Z,
            Direction::Vector => unreachable!(),
        };
        let axis = if !self.global {
            local
        } else if self.direction == Direction::Normal {
            let normal = self
                .world
                .inverse()
                .transpose()
                .transform_vector3(local)
                .normalize_or_zero();
            self.world.inverse().transform_vector3(normal)
        } else {
            self.world.inverse().transform_vector3(local)
        };
        axis * values[0]
    }
    fn extrusion_axis(&self) -> Vec3 {
        let values = if self.direction == Direction::Vector {
            self.drag.as_ref().map_or(self.values, |drag| drag.base)
        } else {
            [1., 0., 0.]
        };
        let local = self.displacement_with_values(None, values);
        if local.length_squared() <= 1e-12 {
            return if self.direction == Direction::Vector && self.global {
                Vec3::X
            } else {
                self.world.transform_vector3(Vec3::X).normalize_or_zero()
            };
        }
        self.world.transform_vector3(local).normalize_or_zero()
    }
}
impl Editor {
    pub(in crate::app) fn mesh_input_gesture_active(&self) -> bool {
        self.modeling
            .preview
            .as_ref()
            .is_some_and(|p| p.drag.is_some() || p.numeric_edit)
    }
    pub(in crate::app) fn mesh_move_dragging(&self) -> bool {
        self.modeling.preview.as_ref().is_some_and(|p| {
            p.drag.is_some() && matches!(p.operation, Operation::Transform(Gizmo::Move))
        })
    }
    pub(in crate::app) fn forget_last_mesh_operation(&mut self) {
        self.modeling.last_operation = None;
    }
    pub(in crate::app) fn validate_last_mesh_operation(&mut self) {
        if self.modeling.last_operation.as_ref().is_some_and(|last| {
            self.history.last_command_id() != Some(last.command)
                || self.scene().id != last.scene
                || self.selected.as_ref() != Some(&last.source.entity)
                || (self
                    .history
                    .pending_changed(&self.state.project, &self.state.images)
                    && self.modeling.preview.is_none())
        }) {
            self.forget_last_mesh_operation();
        }
    }
    pub(super) fn start_mesh_gesture(&mut self) -> bool {
        let Some(p) = self.modeling.preview.as_ref() else {
            return false;
        };
        if p.started {
            return true;
        }
        let amendment = p.amendment;
        let title = p.title();
        let mut entity = p.original.clone();
        let texture = p.texture.as_ref().map(|(id, _)| id.clone());
        if let Some(id) = texture
            && !self.ensure_texture(&id)
        {
            return false;
        }
        if let Some(command) = amendment {
            self.modeling.preview.as_mut().unwrap().rollback_selection =
                Some(self.modeling.selection.clone());
            match self
                .history
                .begin_amend_last(command, &self.state.project, &self.state.images)
            {
                Ok(true) => (),
                Ok(false) => {
                    self.warn("A última operação já não pode ser ajustada.");
                    return false;
                }
                Err(error) => {
                    self.warn(error);
                    return false;
                }
            }
        } else {
            self.history
                .begin(title, &self.state.project, &self.state.images);
        }
        if let Err(error) = primitives::convert(&mut entity) {
            self.history
                .cancel(&mut self.state.project, &mut self.state.images);
            self.warn(error);
            return false;
        }
        let id = entity.id.clone();
        if let Some(target) = self.scene_mut().entity_mut(&id) {
            *target = entity;
        } else {
            self.cancel_mesh_operation();
            return false;
        }
        self.modeling.preview.as_mut().unwrap().started = true;
        true
    }
    pub(super) fn restore_neutral_mesh(&mut self) -> bool {
        let Some(p) = &self.modeling.preview else {
            return false;
        };
        if !p.neutral() {
            return false;
        }
        let original = p.original.clone();
        let selection = p.selection.clone();
        let mut temporary = p.expanded_texture.clone();
        self.remove_preview_texture(&mut temporary);
        *self.scene_mut().entity_mut(&original.id).unwrap() = original.clone();
        let p = self.modeling.preview.as_mut().unwrap();
        p.error = None;
        p.refusal = None;
        p.steps.clear();
        p.needs_space = false;
        p.previous = p.values;
        self.modeling.selection = selection;
        true
    }
    pub(super) fn confirm_mesh_operation(&mut self) {
        let Some(p) = self.modeling.preview.as_ref() else {
            return;
        };
        if p.waits_for_space() {
            self.warn(ALLOW_EXPANSION);
            return;
        }
        // A refused Arredondar stays open on its refusal, which the card shows: no notice, and
        // nothing applied or cancelled until a width passes, Esc or Cancelar.
        if self.modeling.preview.as_mut().unwrap().keep_refusal() {
            return;
        }
        let p = self.modeling.preview.as_ref().unwrap();
        if let Some(reason) = p.blocked() {
            self.warn(reason.clone());
            self.modeling.refusal_told = Some(reason);
            return;
        }
        // A proportional Transform released on an error keeps its last valid values.
        let mut kept = None;
        if let Some(error) = p.error.clone() {
            kept = self.keep_last_valid_transform();
            if kept.is_none() {
                self.cancel_mesh_operation();
                self.warn(format!("Operação cancelada: {error}"));
                return;
            }
        }
        let Some(p) = self.modeling.preview.as_ref() else {
            return;
        };
        if !p.started {
            self.cancel_mesh_operation();
            return;
        }
        // Adjusted until nothing is welded, the last operation stays as it was applied: an
        // empty step would leave nothing in the undo to adjust.
        if p.welds_nothing() {
            self.cancel_mesh_operation();
            self.warn("Nenhum vértice ficaria mais perto de outro que a distância: a mescla anterior foi mantida.");
            return;
        }
        let mut p = self.modeling.preview.take().unwrap();
        let welded = p
            .merged
            .filter(|_| matches!(p.operation, Operation::Merge(_) | Operation::MergeDistance));
        let (operation, entity) = (p.operation, p.entity.clone());
        self.modeling.source = None;
        self.finish_history(true);
        if let Some(command) = self.history.last_command_id()
            && !p.neutral()
            && matches!(
                p.operation,
                Operation::Transform(_)
                    | Operation::Extrude
                    | Operation::Inset
                    | Operation::Bevel
                    | Operation::Loop
                    | Operation::MergeDistance
                    | Operation::Mirror
                    | Operation::Solidify
            )
        {
            p.started = false;
            p.numeric_edit = false;
            p.drag = None;
            p.amendment = None;
            p.rollback_selection = None;
            p.previous = [f32::NAN; 3];
            self.modeling.last_operation = Some(LastOperation {
                command,
                scene: self.scene().id.clone(),
                source: p,
            });
        } else {
            self.forget_last_mesh_operation();
        }
        let _ = self.model_source();
        if operation == Operation::DuplicateFaces {
            // The copies sit on the faces they copy: Mover is at hand to take them away.
            self.transform_ui.gizmo = Gizmo::Move;
        }
        self.modeling.note = None;
        if let Some(said) = kept {
            self.warn(said);
        }
        if let Some((total, removed)) = welded {
            let text = merge_summary(total, removed, true);
            let revision = self
                .scene()
                .entity(&entity)
                .and_then(|e| e.mesh.as_ref())
                .map(EditableMesh::revision);
            self.modeling.note = Some(Note {
                text,
                entity: Some(entity),
                revision,
                selection: self.modeling.selection.clone(),
            });
        }
    }
    /// Takes off the screen the refusal told of a card once it is not what holds the card: the
    /// values changed, or the operation ended.
    fn follow_refusal_told(&mut self) {
        let now = self.modeling.preview.as_ref().and_then(Preview::blocked);
        if let Some(told) = self
            .modeling
            .refusal_told
            .take_if(|told| now.as_ref() != Some(told))
        {
            self.retire_notices(&told);
        }
    }
    pub(in crate::app) fn mesh_preview_panel(&mut self, ui: &mut egui::Ui) {
        if self.modeling.refusal_told.is_some() {
            self.follow_refusal_told();
        }
        if !self
            .modeling
            .preview
            .as_ref()
            .is_some_and(Preview::waits_for_space)
        {
            // The copy was allowed, is not needed any more, or the operation ended.
            self.retire_notices(ALLOW_EXPANSION);
        }
        self.validate_last_mesh_operation();
        let armed = self.modeling.preview.is_some();
        let candidate = if let Some(p) = self.modeling.preview.as_ref() {
            p
        } else if let Some(last) = &self.modeling.last_operation {
            &last.source
        } else {
            return;
        };
        // Only the small controls are copied during drawing. The immutable mesh,
        // original entity and selected component IDs remain borrowed.
        let mut controls = Controls::from(candidate);
        let before = controls.reach();
        let mut edit = Edit::default();
        let (title, trailing): (egui::WidgetText, _) = if armed {
            (candidate.title().into(), "Em prévia")
        } else {
            (small_title(LAST_OPERATION, candidate.title()).into(), "")
        };
        let mut action = None;
        crate::widgets::panel_card(ui, candidate.icon(), title, trailing, armed, |ui| {
            if armed && !candidate.started && !candidate.waits_for_apply() {
                crate::widgets::hint(ui, "Arraste a alça na cena ou informe um valor.");
            } else if !armed {
                crate::widgets::hint(
                    ui,
                    "Ajusta a mesma operação. Ctrl+Z desfaz tudo de uma vez.",
                );
            }
            parameters_scope(ui, |ui| {
                parameters(ui, candidate, &mut controls, &mut edit, !armed);
            });
            for note in &candidate.notes {
                crate::widgets::hint(ui, note);
            }
            step_rows(ui, candidate, &mut edit);
            if candidate.needs_space || candidate.allow_expansion {
                crate::widgets::hint(
                    ui,
                    "A ampliação preserva a pintura e cria uma textura independente para esta peça.",
                );
                let response = crate::studio::check(
                    ui,
                    &mut controls.allow_expansion,
                    "Criar cópia ampliada (2×)",
                );
                if response.changed() {
                    edit.changed = true;
                    edit.ended = true;
                }
            }
            refusal_rows(ui, candidate, armed, &mut controls, &mut edit);
            if armed {
                action = footer(ui, candidate);
            }
        });
        match action {
            Some(true) => {
                self.confirm_mesh_operation();
                return;
            }
            Some(false) => {
                self.cancel_mesh_operation();
                return;
            }
            None => {}
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        if edit.invalid {
            if armed {
                self.cancel_mesh_operation();
            }
            self.warn("Valor inválido. A operação foi restaurada; informe um número dentro dos limites do campo.");
            return;
        }
        // A radius, shape or "Só a parte ligada" chosen on the card is the next default too.
        if edit.changed {
            self.adopt_card_reach(before, controls.reach());
        }
        if armed {
            let candidate = self.modeling.preview.as_mut().unwrap();
            let segments = candidate.count != controls.count;
            controls.apply(candidate);
            if segments {
                candidate.refresh_plan();
            }
            if edit.changed {
                candidate.previous = [f32::NAN; 3];
                // A card that waits for Aplicar is no gesture in progress: the window may lose
                // the focus and find it open when it comes back. Nor is a click on "Usar".
                candidate.numeric_edit = !candidate.waits_for_apply() && !edit.used;
            }
            if edit.previews_only() {
                // Neither is the field edit that the click on the card ended.
                candidate.numeric_edit = false;
            }
            if edit.changed {
                self.update_mesh_preview();
            }
            if edit.whole_curve {
                self.select_whole_curve();
            }
            // A card that waits for Aplicar is not applied by the end of an edit, only by
            // Enter. While it is refused Enter leaves it open: the reason is on the card.
            let (waits, ready) = self.modeling.preview.as_ref().map_or((false, false), |p| {
                (p.waits_for_apply(), p.started && p.blocked().is_none())
            });
            if edit.applies(waits, ready, enter) {
                self.confirm_mesh_operation();
            }
        } else if edit.whole_curve {
            // The last operation again, on the whole curve: in preview, applied by Aplicar or
            // Enter as one step with it.
            let last = self.modeling.last_operation.as_ref().unwrap();
            let mut candidate = last.source.clone();
            candidate.amendment = Some(last.command);
            let added = candidate.select_whole_curve();
            let total = candidate.selection.ids.len();
            if added > 0 {
                self.modeling.preview = Some(candidate);
                self.update_mesh_preview();
            }
            self.inform(super::rounding::whole_curve_text(added, total));
        } else if edit.changed {
            // A real adjustment needs its own mutable preview and rollback state.
            let mut candidate = self
                .modeling
                .last_operation
                .as_ref()
                .unwrap()
                .source
                .clone();
            let segments = candidate.count != controls.count;
            controls.apply(&mut candidate);
            if segments {
                candidate.refresh_plan();
            }
            candidate.amendment = self.modeling.last_operation.as_ref().map(|p| p.command);
            candidate.numeric_edit = true;
            candidate.previous = [f32::NAN; 3];
            self.modeling.preview = Some(candidate);
            self.update_mesh_preview();
            if edit.ended || enter {
                self.confirm_mesh_operation();
            }
        }
    }
    /// "Selecionar a curva toda" on the Arredondar in preview: the selection of its source goes
    /// on along the curves, and the plan and the preview follow it.
    fn select_whole_curve(&mut self) {
        let Some(p) = self.modeling.preview.as_mut() else {
            return;
        };
        let added = p.select_whole_curve();
        let total = p.selection.ids.len();
        if added > 0 {
            self.update_mesh_preview();
        }
        self.inform(super::rounding::whole_curve_text(added, total));
    }
    /// Constant-screen-size operation handle; displacement comes from a world ray
    /// intersecting a plane through the source selection, never screen pixels as units.
    pub(super) fn direct_topology_gizmo(&mut self, ui: &mut egui::Ui, rect: Rect) -> bool {
        self.validate_last_mesh_operation();
        let from_last = self.modeling.preview.is_none();
        let Some(p) = self
            .modeling
            .preview
            .as_ref()
            .or_else(|| {
                self.modeling
                    .last_operation
                    .as_ref()
                    .map(|last| &last.source)
            })
            .filter(|p| {
                matches!(
                    p.operation,
                    Operation::Extrude | Operation::Inset | Operation::Bevel
                )
            })
        else {
            return false;
        };
        let center = p.world.transform_point3(p.center);
        let axis = if p.operation == Operation::Extrude {
            p.extrusion_axis()
        } else {
            p.world.transform_vector3(Vec3::X).normalize_or_zero()
        };
        let Some(origin) = project(&self.camera, rect, center) else {
            return false;
        };
        let projected = project(&self.camera, rect, center + axis).map_or(Vec2::X, |p| p - origin);
        // A nudge off an orthographic view measures like the view itself: the plane through the
        // axis would lie almost in the ray and throw the face away.
        let along_view = self.camera.along_orthographic_view(axis) || projected.length() <= 0.5;
        let direction = if along_view {
            Vec2::new(0.7, -0.7)
        } else {
            projected.normalized()
        };
        // Keep the operation handle outside the transform handles' ring. Both
        // remain available after applying, without competing for egui hit testing.
        let endpoint = origin + direction * 104.;
        let color = crate::theme::ACCENT_BRIGHT;
        let painter = ui.painter_at(rect);
        painter.line_segment([origin, endpoint], egui::Stroke::new(2., color));
        painter.circle_filled(endpoint, 6., color);
        painter.text(
            endpoint + Vec2::new(8., -7.),
            egui::Align2::LEFT_BOTTOM,
            p.title(),
            egui::FontId::proportional(12.),
            color,
        );
        // Held at the widest width of the selection: a short mark across the handle, and the
        // pointer that went on beyond it tied to it by a dashed line.
        if p.operation == Operation::Bevel && p.at_bevel_max() {
            let mark = crate::theme::HIGHLIGHT;
            let across = Vec2::new(-direction.y, direction.x) * 14.;
            painter.line_segment(
                [endpoint - across, endpoint + across],
                egui::Stroke::new(2., mark),
            );
            painter.text(
                endpoint + Vec2::new(-16., 19.),
                egui::Align2::LEFT_TOP,
                "máx.",
                egui::FontId::proportional(11.5),
                mark,
            );
            if p.drag.is_some()
                && let Some(pointer) = ui.input(|i| i.pointer.latest_pos())
                && pointer.distance(endpoint) > 8.
            {
                painter.extend(egui::Shape::dashed_line(
                    &[endpoint, pointer],
                    egui::Stroke::new(1.2, color.gamma_multiply(0.7)),
                    4.,
                    4.,
                ));
            }
        }
        let handle = Rect::from_center_size(endpoint, Vec2::splat(22.));
        let response=ui.interact(handle,ui.id().with("direct_topology_handle"),Sense::drag())
            .on_hover_text("Arraste para ajustar; solte para aplicar. Esc cancela o gesto. Alt suspende o encaixe.");
        let pressed = ui.input(|i| !i.modifiers.ctrl && i.pointer.primary_pressed());
        if pressed
            && response.contains_pointer()
            && let Some(pointer) = ui
                .input(|i| i.pointer.interact_pos())
                .filter(|p| handle.contains(*p) && self.viewport_free_at(rect, *p))
        {
            let (_, view) = self.camera.ray(
                [rect.width() as u32, rect.height() as u32],
                [(origin.x - rect.min.x), (origin.y - rect.min.y)],
            );
            let normal = (view - axis * view.dot(axis)).normalize_or_zero();
            let parallel = along_view || normal.length_squared() < 0.5;
            let normal = if parallel { view } else { normal };
            let measure_axis = if parallel {
                super::viewport::plane(&self.camera, rect, origin + direction * 60., center, normal)
                    .map_or(axis, |point| (point - center).normalize_or_zero())
            } else {
                axis
            };
            if let Some(hit) = super::viewport::plane(&self.camera, rect, pointer, center, normal) {
                if from_last {
                    let last = self.modeling.last_operation.as_ref().unwrap();
                    let mut candidate = last.source.clone();
                    candidate.amendment = Some(last.command);
                    candidate.previous = [f32::NAN; 3];
                    candidate.rollback_selection = Some(self.modeling.selection.clone());
                    self.modeling.preview = Some(candidate);
                }
                let p = self.modeling.preview.as_mut().unwrap();
                p.drag = Some(Drag {
                    axis: None,
                    start: pointer,
                    direction,
                    base: if p.operation == Operation::Inset {
                        [p.inner_size, 0., 0.]
                    } else {
                        p.handle_base()
                    },
                    plane_origin: center,
                    plane_normal: normal,
                    world_axis: measure_axis,
                    start_world: hit,
                });
            }
        }
        let mut moved = false;
        let mut release = false;
        if let Some(p) = self.modeling.preview.as_mut()
            && let Some(drag) = &p.drag
        {
            let before = (p.values, p.inner_size);
            if let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) {
                if p.operation == Operation::Inset {
                    p.inner_size = (drag.base[0]
                        - (pointer - drag.start).dot(drag.direction) * 0.5)
                        .clamp(0.01, 100.);
                } else if let Some(hit) = super::viewport::plane(
                    &self.camera,
                    rect,
                    pointer,
                    drag.plane_origin,
                    drag.plane_normal,
                ) {
                    let mut distance = (hit - drag.start_world).dot(drag.world_axis);
                    if !p.global || p.operation == Operation::Bevel {
                        distance /= p
                            .world
                            .transform_vector3(
                                p.world
                                    .inverse()
                                    .transform_vector3(axis)
                                    .normalize_or_zero(),
                            )
                            .length()
                            .max(1e-8);
                    }
                    let snap = self.view.snap_grid && !ui.input(|i| i.modifiers.alt);
                    // Arredondar snaps its width to the field's step, not to the grid, which
                    // would jump from 0 past the room of a small piece.
                    if snap && p.operation != Operation::Bevel {
                        distance = (distance / self.view.grid_size).round() * self.view.grid_size;
                    }
                    if p.operation == Operation::Extrude && p.direction == Direction::Vector {
                        p.values = vector_drag_values(p.world, p.global, drag.base, axis, distance);
                    } else if p.operation == Operation::Bevel {
                        let width = super::rounding::handle_width(
                            drag.base[0],
                            distance,
                            snap.then(|| p.width_step()),
                            p.bevel_max(),
                        );
                        p.values[0] = width;
                    } else {
                        p.values[0] = drag.base[0] + distance;
                    }
                }
                moved = before != (p.values, p.inner_size);
                if moved {
                    p.previous = [f32::NAN; 3];
                }
            }
            release = !ui.input(|i| i.pointer.primary_down());
            if release {
                p.drag = None;
            }
        }
        if moved {
            self.update_mesh_preview();
        }
        if release {
            self.confirm_mesh_operation();
        }
        moved
            || release
            || self
                .modeling
                .preview
                .as_ref()
                .is_some_and(|p| p.drag.is_some())
    }
}

#[derive(Default)]
struct Edit {
    changed: bool,
    ended: bool,
    invalid: bool,
    /// "Usar" chose the width: a change to preview, no gesture to end.
    used: bool,
    /// "Selecionar a curva toda" was clicked.
    whole_curve: bool,
}
/// UI values have no mesh, pixels, component arrays or gesture ownership. The edição
/// proporcional is kept flat, so the whole stays within 32 bytes: a nested `Reach` would bring
/// its own padding.
#[derive(Clone, Copy, PartialEq)]
struct Controls {
    values: [f32; 3],
    inner_size: f32,
    count: u32,
    prop_radius: f32,
    per_face: bool,
    direction: Direction,
    allow_expansion: bool,
    axis: mirror::Axis,
    weld: bool,
    prop_on: bool,
    prop_falloff: Falloff,
    prop_connected: bool,
}
const _: () = assert!(std::mem::size_of::<Controls>() <= 32);
impl From<&Preview> for Controls {
    fn from(p: &Preview) -> Self {
        let reach = p.proportional.reach;
        Self {
            values: p.values,
            inner_size: p.inner_size,
            count: p.count,
            prop_radius: reach.radius,
            per_face: p.per_face,
            direction: p.direction,
            allow_expansion: p.allow_expansion,
            axis: p.axis,
            weld: p.weld,
            prop_on: p.proportional.on,
            prop_falloff: reach.falloff,
            prop_connected: reach.connected,
        }
    }
}
impl Controls {
    fn reach(&self) -> Reach {
        Reach {
            radius: self.prop_radius,
            falloff: self.prop_falloff,
            connected: self.prop_connected,
        }
    }
    fn apply(self, p: &mut Preview) {
        p.values = self.values;
        p.inner_size = self.inner_size;
        p.count = self.count;
        p.per_face = self.per_face;
        p.direction = self.direction;
        p.allow_expansion = self.allow_expansion;
        // Espelhar geometria: a weld still as the card gives it for the axis follows a new
        // axis, so choosing an axis never brings the refusal of a weld nobody asked for.
        let follows = p.operation == Operation::Mirror
            && self.axis != p.axis
            && self.weld == p.weld
            && p.weld == super::welds_by_default(&p.source, &p.original, p.axis);
        p.weld = if follows {
            super::welds_by_default(&p.source, &p.original, self.axis)
        } else {
            self.weld
        };
        p.axis = self.axis;
        // Only a Transform takes it, and its weights are computed again only on a change.
        p.set_proportional(self.prop_on, self.reach());
    }
}
fn vector_direction(world: Mat4, global: bool, axis: Vec3) -> Vec3 {
    if global {
        axis
    } else {
        world.inverse().transform_vector3(axis).normalize_or_zero()
    }
}
fn vector_drag_values(
    world: Mat4,
    global: bool,
    base: [f32; 3],
    axis: Vec3,
    distance: f32,
) -> [f32; 3] {
    (Vec3::from(base) + vector_direction(world, global, axis) * distance).to_array()
}
impl Edit {
    fn numeric(&mut self, response: egui::Response) {
        self.changed |= response.changed();
        self.ended |= response.drag_stopped() || response.lost_focus();
    }
    fn option(&mut self, response: egui::Response, applied: bool) {
        if response.changed() {
            self.changed |= applied;
            self.ended |= applied;
        }
    }
    /// A choice of a card that is always on its preview: one click is the whole edit.
    fn choice(&mut self, changed: bool) {
        self.changed |= changed;
        self.ended |= changed;
    }
    /// "Usar" or "Selecionar a curva toda": the card asked for a preview without applying.
    fn previews_only(&self) -> bool {
        self.used || self.whole_curve
    }
    /// Whether this frame applies a card in preview. A field that lost the focus to the click
    /// on "Usar" or "Selecionar a curva toda" ends its edit in the same frame, and the card's
    /// choice wins: the preview stays until Aplicar or Enter.
    fn applies(&self, waits: bool, ready: bool, enter: bool) -> bool {
        self.ended && !waits && !self.previews_only() || enter && ready
    }
}
/// Field IDs independent of what comes before them. The hint above the fields disappears
/// once a gesture starts; positional IDs would then hand an ongoing drag to the next field.
/// Laid out within the card's width, so a row that asked for more never widens the side
/// panel and pushes what follows past its edge.
fn parameters_scope(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    crate::widgets::keep_width(ui, |ui| {
        ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt("mesh_operation_parameters")
                .global_scope(true),
            add,
        );
    });
}
fn parameters(
    ui: &mut egui::Ui,
    p: &Preview,
    controls: &mut Controls,
    edit: &mut Edit,
    adjusting: bool,
) {
    use crate::widgets::{hint, label_column, property_row_with, toggle};
    let applied = p.started || p.amendment.is_some() || adjusting;
    let mut invalid = false;
    // One label column per block, wide enough that no label of that block is cut: a column
    // sized for every operation's labels would leave the Transform's three fields no room.
    let column = match p.operation {
        Operation::Transform(_) => label_column(
            ui,
            &[
                "Deslocamento",
                "Rotação",
                "Escala",
                "Proporcional",
                "Raio",
                "Forma",
                "Só a parte ligada",
            ],
        ),
        _ => label_column(
            ui,
            &[
                "Tamanho interno",
                "Distância",
                "Direção",
                "Cada face",
                "Largura",
                "Segmentos",
                "Quantidade de cortes",
                "Deslizamento",
                "Alcance",
                "Eixo",
                "Soldar no plano",
                "Espessura",
            ],
        ),
    };
    // Numeric fields fill the field column, as in the other inspector rows.
    let fill = |ui: &mut egui::Ui, parts: f32| {
        let gap = ui.spacing().item_spacing.x;
        ui.spacing_mut().interact_size.x =
            ((ui.available_width() - gap * (parts - 1.)) / parts).max(24.);
    };
    match p.operation {
        Operation::Transform(tool) => {
            let label = match tool {
                Gizmo::Move => "Deslocamento",
                Gizmo::Rotate => "Rotação",
                Gizmo::Scale => "Escala",
            };
            // Beside the label while each field can show a value with two decimals; on a line
            // of its own under it in a narrower panel.
            let width = super::numeric::axis_fields_width(ui);
            crate::widgets::property_row_fit(
                ui,
                column,
                label,
                "Valores aplicados aos componentes selecionados.",
                width,
                |ui| {
                    // Each field keeps its share of the row, two decimals at most (Y and Z
                    // show two already), so the card never grows past the panel.
                    let speed = if tool == Gizmo::Rotate { 1. } else { 0.02 };
                    let fields = super::numeric::axis_fields(
                        ui,
                        &mut controls.values,
                        speed,
                        2,
                        &mut invalid,
                    );
                    for response in fields {
                        edit.numeric(response);
                    }
                },
            );
            proportional_rows(ui, p, controls, edit, column, &mut invalid);
        }
        Operation::Extrude | Operation::Inset => {
            if p.operation == Operation::Extrude {
                if controls.direction != Direction::Vector {
                    property_row_with(
                        ui,
                        column,
                        "Distância",
                        "Quanto a região avança na direção escolhida.",
                        |ui| {
                            fill(ui, 1.);
                            edit.numeric(super::numeric::float(
                                ui,
                                "",
                                &mut controls.values[0],
                                0.02,
                                None,
                                &mut invalid,
                            ));
                        },
                    );
                }
                property_row_with(
                    ui,
                    column,
                    "Direção",
                    if p.global {
                        "Coordenadas globais."
                    } else {
                        "Coordenadas locais."
                    },
                    |ui| {
                        let width = crate::widgets::combo_inner_width(ui, ui.available_width());
                        egui::ComboBox::from_id_salt("extrude_direction")
                            .width(width)
                            .selected_text(match controls.direction {
                                Direction::Normal => "Normal da face",
                                Direction::X => "Eixo X",
                                Direction::Y => "Eixo Y",
                                Direction::Z => "Eixo Z",
                                Direction::Vector => "Vetor (avançado)",
                            })
                            .show_ui(ui, |ui| {
                                for (value, label) in [
                                    (Direction::Normal, "Normal da face"),
                                    (Direction::X, "Eixo X"),
                                    (Direction::Y, "Eixo Y"),
                                    (Direction::Z, "Eixo Z"),
                                    (Direction::Vector, "Vetor (avançado)"),
                                ] {
                                    edit.option(
                                        ui.selectable_value(&mut controls.direction, value, label),
                                        applied,
                                    );
                                }
                            });
                    },
                );
                if controls.direction == Direction::Vector {
                    property_row_with(ui, column, "Vetor", "Deslocamento em X, Y e Z.", |ui| {
                        fill(ui, 3.);
                        for (axis, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                            edit.numeric(super::numeric::float(
                                ui,
                                label,
                                &mut controls.values[axis],
                                0.02,
                                None,
                                &mut invalid,
                            ));
                        }
                    });
                }
            }
            if p.selection.mode == Mode::Face {
                property_row_with(
                    ui,
                    column,
                    "Tamanho interno",
                    "Proporção linear: 50% reduz cada dimensão pela metade. A moldura permanece no plano original. Use maior que 0% até 100%.",
                    |ui| {
                        let gap = ui.spacing().item_spacing.x;
                        ui.spacing_mut().interact_size.x =
                            (ui.available_width() - gap - 14.).max(24.);
                        edit.numeric(super::numeric::float(
                            ui,
                            "",
                            &mut controls.inner_size,
                            0.5,
                            Some(0.001..=100.),
                            &mut invalid,
                        ));
                        ui.label("%");
                    },
                );
                property_row_with(
                    ui,
                    column,
                    "Cada face",
                    "Cada face selecionada vira uma região independente.",
                    |ui| {
                        let response = toggle(ui, &mut controls.per_face, "Cada face independente");
                        edit.option(response, applied);
                        ui.label(
                            egui::RichText::new("independente")
                                .size(12.)
                                .color(crate::theme::TEXT_MUTED),
                        );
                    },
                );
            }
        }
        Operation::Bevel => {
            let step = p.width_step();
            property_row_with(
                ui,
                column,
                "Largura",
                "Distância da quina até o novo contorno.",
                |ui| {
                    fill(ui, 1.);
                    edit.numeric(super::numeric::float(
                        ui,
                        "",
                        &mut controls.values[0],
                        super::rounding::field_speed(step),
                        Some(0. ..=100.),
                        &mut invalid,
                    ));
                },
            );
            // After the width, so that the fields keep their place (E1). The line takes one
            // auto id whether it shows or not: new segments may make it come or go, and the
            // Segmentos field after it must keep its id through that, or it loses its drag.
            if let Some(max) = p.bevel_max() {
                let shown = super::rounding::written(max, step);
                ui.push_id("bevel_widest", |ui| {
                    if super::rounding::same_width(controls.values[0], max, step) {
                        ui.label(
                            egui::RichText::new(format!("No máximo desta seleção: {shown}."))
                                .size(12.)
                                .color(crate::theme::HIGHLIGHT),
                        );
                    } else {
                        hint(ui, &format!("Até {shown} nesta seleção."));
                    }
                });
            } else {
                ui.skip_ahead_auto_ids(1);
            }
            property_row_with(
                ui,
                column,
                "Segmentos",
                "Mais segmentos deixam a curva mais suave.",
                |ui| {
                    fill(ui, 1.);
                    let r =
                        super::numeric::integer(ui, "", &mut controls.count, 1..=16, &mut invalid);
                    if applied {
                        edit.numeric(r);
                    }
                },
            );
        }
        Operation::Loop => {
            property_row_with(
                ui,
                column,
                "Quantidade de cortes",
                "Cortes paralelos inseridos de uma vez.",
                |ui| {
                    fill(ui, 1.);
                    let r =
                        super::numeric::integer(ui, "", &mut controls.count, 1..=64, &mut invalid);
                    if applied {
                        edit.numeric(r);
                    }
                },
            );
            if applied {
                property_row_with(
                    ui,
                    column,
                    "Deslizamento",
                    "Move o corte entre as arestas vizinhas, de -1 a 1.",
                    |ui| {
                        fill(ui, 1.);
                        edit.numeric(super::numeric::float(
                            ui,
                            "",
                            &mut controls.values[1],
                            0.01,
                            Some(-1. ..=1.),
                            &mut invalid,
                        ));
                    },
                );
            }
            if !p.started {
                hint(
                    ui,
                    "Clique na aresta apontada para inserir; arraste para deslizar.",
                );
            }
        }
        Operation::Knife => {
            hint(
                ui,
                "Clique nas bordas para traçar. Duplo clique ou Enter aplica o percurso uma única vez.",
            );
        }
        Operation::MergeDistance => {
            property_row_with(
                ui,
                column,
                "Distância",
                "Vértices mais próximos que esta distância, em metros, se juntam.",
                |ui| {
                    fill(ui, 1.);
                    edit.numeric(super::numeric::float(
                        ui,
                        "",
                        &mut controls.values[0],
                        0.001,
                        Some(0.0001..=100.),
                        &mut invalid,
                    ));
                },
            );
            property_row_with(
                ui,
                column,
                "Alcance",
                "Os vértices da seleção; sem seleção, todos os da peça.",
                |ui| {
                    ui.label(egui::RichText::new(merge_reach(&p.selection)).size(12.5));
                },
            );
            if let Some((total, removed)) = p.merged.filter(|_| p.error.is_none()) {
                ui.colored_label(
                    crate::theme::HIGHLIGHT,
                    merge_summary(total, removed, !p.started && adjusting),
                );
            }
            hint(
                ui,
                "Vértices mais próximos que a distância se juntam no meio deles. Sem seleção, vale para a peça inteira.",
            );
        }
        Operation::Mirror => {
            property_row_with(
                ui,
                column,
                "Eixo",
                "Eixo local da peça ao longo do qual a cópia é virada. O plano do espelho passa pelo pivô.",
                |ui| {
                    let changed = crate::widgets::segmented_columns(
                        ui,
                        &mut controls.axis,
                        &[
                            (mirror::Axis::X, "X"),
                            (mirror::Axis::Y, "Y"),
                            (mirror::Axis::Z, "Z"),
                        ],
                        ui.available_width(),
                    );
                    edit.choice(changed);
                },
            );
            property_row_with(
                ui,
                column,
                "Soldar no plano",
                "Junta as duas metades nos vértices que estão sobre o plano e tira as faces deitadas nele.",
                |ui| {
                    let response = toggle(ui, &mut controls.weld, "Soldar no plano");
                    edit.choice(response.changed());
                    ui.label(
                        egui::RichText::new(if controls.weld { "Ligado" } else { "Desligado" })
                            .size(12.5),
                    );
                },
            );
            hint(
                ui,
                "Cria a outra metade do outro lado do pivô da peça. Com a solda, os vértices sobre o plano juntam as duas metades numa peça fechada. A cópia divide a pintura com o original.",
            );
        }
        Operation::Solidify => {
            property_row_with(
                ui,
                column,
                "Espessura",
                "Distância entre a superfície e a cópia, em metros.",
                |ui| {
                    fill(ui, 1.);
                    edit.numeric(super::numeric::float(
                        ui,
                        "",
                        &mut controls.values[0],
                        0.01,
                        None,
                        &mut invalid,
                    ));
                },
            );
            hint(
                ui,
                "Transforma uma superfície aberta numa peça com paredes. Valor positivo cresce para dentro; negativo, para fora. No modo Objeto vale para a peça inteira.",
            );
        }
        _ => (),
    }
    edit.invalid = invalid;
}
/// The rows of the edição proporcional under a Transform's values, and what it took along. The
/// card is also the last operation's, so turning it on there runs the move again with it, as
/// one step.
fn proportional_rows(
    ui: &mut egui::Ui,
    p: &Preview,
    controls: &mut Controls,
    edit: &mut Edit,
    column: f32,
    invalid: &mut bool,
) {
    use crate::widgets::{hint, property_row_with, segmented_glyphs, toggle};
    // What a switch or a choice is set to, beside it, only where the longest of its words fits:
    // a narrow panel would cut it at its edge, and the control itself shows it.
    let state = |ui: &mut egui::Ui, shown: &str, words: &[&str]| {
        let width = |text: &str| {
            ui.painter()
                .layout_no_wrap(
                    text.to_owned(),
                    egui::FontId::proportional(12.5),
                    egui::Color32::WHITE,
                )
                .size()
                .x
        };
        let longest = words.iter().map(|w| width(w)).fold(0., f32::max);
        if longest <= ui.available_width() - ui.spacing().item_spacing.x {
            ui.label(egui::RichText::new(shown).size(12.5));
        }
    };
    // The values above, the edição proporcional below, as on the board.
    ui.separator();
    property_row_with(
        ui,
        column,
        "Proporcional",
        "Leva também os pontos em volta, dentro do raio.",
        |ui| {
            let response = toggle(ui, &mut controls.prop_on, "Proporcional");
            edit.choice(response.changed());
            let shown = if controls.prop_on {
                "Ligada"
            } else {
                "Desligada"
            };
            state(ui, shown, &["Ligada", "Desligada"]);
        },
    );
    if !controls.prop_on {
        return;
    }
    property_row_with(
        ui,
        column,
        "Raio",
        "Até onde os pontos em volta acompanham, em metros do mundo.",
        |ui| {
            ui.spacing_mut().interact_size.x = ui.available_width().clamp(24., 90.);
            edit.numeric(super::numeric::metres(
                ui,
                "",
                &mut controls.prop_radius,
                0.01,
                MIN_RADIUS..=MAX_RADIUS,
                invalid,
            ));
        },
    );
    let shapes = crate::widgets::segmented_glyphs_width(
        super::proportional::SHAPES.len(),
        super::proportional::SHAPE_CELL,
    );
    crate::widgets::property_row_fit(
        ui,
        column,
        "Forma",
        "Como o movimento cai até a borda do raio.",
        shapes,
        |ui| {
            // The curves need room to tell apart: glyphs wider than an icon cell's.
            let width = super::proportional::SHAPE_CELL;
            let changed = segmented_glyphs(
                ui,
                &mut controls.prop_falloff,
                &super::proportional::SHAPES,
                width,
                super::proportional::SHAPE_GLYPH,
            );
            edit.choice(changed);
            // The name only where the longest one fits, so it never shows for some shapes
            // and not others; each button names its shape on hover.
            ui.spacing_mut().item_spacing.x = 4.;
            let names = super::proportional::SHAPES.map(|(_, _, name, _)| name);
            state(
                ui,
                super::proportional::falloff_name(controls.prop_falloff),
                &names,
            );
        },
    );
    property_row_with(
        ui,
        column,
        "Só a parte ligada",
        super::proportional::CONNECTED_TIP,
        |ui| {
            let response = toggle(ui, &mut controls.prop_connected, "Só a parte ligada");
            edit.choice(response.changed());
            let shown = if controls.prop_connected {
                "Ligado"
            } else {
                "Desligado"
            };
            state(ui, shown, &["Ligado", "Desligado"]);
        },
    );
    if let Some(note) = p.proportional_note() {
        hint(ui, &note);
    }
    if let Some(folds) = p.folds_note() {
        hint(ui, &folds);
    }
    if let Some(view) = p.proportional.view_name {
        hint(ui, &super::proportional::view_note(view));
    }
}
/// The refusal of the preview under its fields and, for a refused Arredondar with a width
/// that passes, "Usar", which puts that width in Largura and previews it without applying.
fn refusal_rows(
    ui: &mut egui::Ui,
    p: &Preview,
    armed: bool,
    controls: &mut Controls,
    edit: &mut Edit,
) {
    let Some(error) = &p.error else {
        return;
    };
    ui.colored_label(crate::theme::WARNING, error);
    if let Some(hint) = p.refusal_hint() {
        crate::widgets::hint(ui, hint);
    }
    if let Some(width) = p.bevel_use().filter(|_| armed) {
        let label = format!("Usar {}", super::rounding::written(width, p.width_step()));
        let response = ui.button(label);
        crate::icons::register_qa(ui, "Usar a largura", response.rect);
        if response.clicked() {
            controls.values[0] = width;
            edit.changed = true;
            edit.used = true;
        }
    }
}
/// The note of the ends of an Arredondar that close in a step, in the place of the notes, and
/// the button that selects the rest of the curves they stop on.
fn step_rows(ui: &mut egui::Ui, p: &Preview, edit: &mut Edit) {
    let Some(note) = p.step_note() else {
        return;
    };
    crate::widgets::hint(ui, &note);
    let button = egui::Button::new("Selecionar a curva toda")
        .fill(crate::theme::BG_HEADER)
        .min_size(egui::vec2(ui.available_width(), 28.));
    let response = ui.add(button).on_hover_text(
        "Soma à seleção as arestas que seguem a mesma curva até as quinas, para o arredondamento \
         acompanhar a curva sem degrau.",
    );
    crate::icons::register_qa(ui, "Selecionar a curva toda", response.rect);
    if response.clicked() {
        edit.whole_curve = true;
    }
}
/// The title of a card with what it is ("Última operação · ") small before its name: the
/// longest name fits the panel as it opens.
pub(super) fn small_title(what: &str, name: &str) -> egui::text::LayoutJob {
    use crate::theme;
    let mut title = egui::text::LayoutJob::default();
    for (text, font, color) in [
        (what, egui::FontId::proportional(11.5), theme::TEXT_MUTED),
        (name, theme::medium(12.5), theme::TEXT),
    ] {
        let mut format = egui::TextFormat::simple(font, color);
        format.valign = egui::Align::Center;
        title.append(text, 0., format);
    }
    title
}
/// Aplicar and Cancelar of a card in preview: Some(true) to apply, Some(false) to cancel.
fn footer(ui: &mut egui::Ui, p: &Preview) -> Option<bool> {
    ui.add_space(4.);
    ui.separator();
    let blocked = p.blocked().is_some();
    let space = !blocked && p.waits_for_space();
    let ready = p.started && !blocked && !space;
    let [apply, cancel] = crate::widgets::apply_cancel(ui, ready, 0., |_| {});
    let apply = apply
        .on_hover_text("Aplica a operação com os valores atuais.")
        .on_disabled_hover_text(if space {
            "Marque Criar cópia ampliada (2×) ou cancele."
        } else if !blocked {
            "Arraste a alça ou informe um valor primeiro."
        } else if p.operation == Operation::Bevel {
            "Ajuste a largura até a prévia ser aceita, ou cancele."
        } else {
            "Ajuste os valores até a prévia ser aceita, ou cancele."
        });
    let cancel = cancel.on_hover_text("Descarta a prévia; a peça volta ao estado anterior.");
    if apply.clicked() {
        Some(true)
    } else {
        cancel.clicked().then_some(false)
    }
}
/// Which vertices a weld by distance looks at, as the card says it.
fn merge_reach(selection: &Components) -> &'static str {
    if selection.ids.is_empty() {
        "Peça inteira"
    } else {
        "Vértices selecionados"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn preview() -> Preview {
        let source = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
        let selection = Components {
            mode: Mode::Face,
            ids: vec![source.data().faces[0].id],
            through: false,
        };
        Preview {
            values: [0.3, 0., 0.],
            world: Mat4::from_scale_rotation_translation(
                Vec3::new(-2., 3., 0.75),
                glam::Quat::from_rotation_z(0.7),
                Vec3::new(4., -2., 1.),
            ),
            inner_size: 70.,
            ..Preview::sample(source, selection, Operation::Extrude)
        }
    }
    #[test]
    fn borrowed_displacement_keeps_source_and_uses_inverse_transpose_normal() {
        let mut p = preview();
        p.global = true;
        let normal = p.source.prepared().face_normals[0];
        let expected = p
            .world
            .inverse()
            .transpose()
            .transform_vector3(normal)
            .normalize();
        assert!(p.extrusion_axis().abs_diff_eq(expected, 1e-5));
        assert!(
            p.world
                .transform_vector3(p.displacement(None))
                .abs_diff_eq(expected * 0.3, 1e-5)
        );
        assert_eq!(p.values, [0.3, 0., 0.]);
        assert_eq!(
            p.original.mesh.as_ref().unwrap().revision(),
            p.source.revision()
        );
    }
    #[test]
    fn vector_handle_updates_all_coordinates_in_local_and_global_space() {
        let mut p = preview();
        p.direction = Direction::Vector;
        p.values = [1., 2., 3.];
        for global in [false, true] {
            p.global = global;
            let axis = p.extrusion_axis();
            let next = vector_drag_values(p.world, global, p.values, axis, 0.5);
            let expected = Vec3::from(p.values) + Vec3::from(p.values).normalize() * 0.5;
            assert!(Vec3::from(next).abs_diff_eq(expected, 1e-5));
            assert!(next.into_iter().zip(p.values).all(|(a, b)| a != b));
            let local = p.displacement(None);
            let expected_world = if global {
                Vec3::from(p.values)
            } else {
                p.world.transform_vector3(Vec3::from(p.values))
            };
            assert!(
                p.world
                    .transform_vector3(local)
                    .abs_diff_eq(expected_world, 1e-5)
            );
        }
    }
    #[test]
    fn vector_handle_keeps_press_axis_when_drag_crosses_zero() {
        let mut p = preview();
        p.direction = Direction::Vector;
        p.values = [1., 2., 3.];
        let axis = p.extrusion_axis();
        p.drag = Some(Drag {
            axis: None,
            start: Pos2::ZERO,
            direction: Vec2::X,
            base: p.values,
            plane_origin: Vec3::ZERO,
            plane_normal: Vec3::Z,
            world_axis: axis,
            start_world: Vec3::ZERO,
        });
        p.values = [-1., -2., -3.];
        assert!(p.extrusion_axis().abs_diff_eq(axis, 1e-5));
        p.drag = None;
        p.values = [0.; 3];
        p.global = true;
        assert_eq!(p.extrusion_axis(), Vec3::X);
    }
    #[test]
    fn dragging_width_stays_on_width_when_the_hint_above_disappears() {
        fn text_center(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
            fn find(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
                match shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label)),
                    _ => None,
                }
            }
            output
                .shapes
                .iter()
                .find_map(|shape| find(&shape.shape, label))
                .unwrap_or_else(|| panic!("UI text not rendered: {label}"))
        }
        let mut p = preview();
        p.operation = Operation::Bevel;
        p.values = [0.05, 0., 0.];
        p.count = 3;
        let mut controls = Controls::from(&p);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        // The panel's hint only shows before the gesture starts, as in mesh_preview_panel.
        let frame = |controls: &mut Controls, hint: bool, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400., 300.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if hint {
                            crate::widgets::hint(ui, "Arraste a alça na cena ou informe um valor.");
                        }
                        let mut edit = Edit::default();
                        parameters_scope(ui, |ui| {
                            parameters(ui, &p, controls, &mut edit, false);
                        });
                    });
                },
            )
        };
        let output = frame(&mut controls, true, vec![]);
        let start = text_center(&output, "0,05");
        let press = egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut controls,
            true,
            vec![egui::Event::PointerMoved(start), press],
        );
        for step in 1..=4 {
            let position = start + egui::vec2(step as f32 * 15., 0.);
            frame(
                &mut controls,
                false,
                vec![egui::Event::PointerMoved(position)],
            );
        }
        frame(
            &mut controls,
            false,
            vec![egui::Event::PointerButton {
                pos: start + egui::vec2(60., 0.),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(controls.values[0] > 0.05, "Largura did not follow the drag");
        assert_eq!(controls.count, 3, "The drag moved to Segmentos");
    }

    #[test]
    fn dragging_segments_stays_on_segments_when_the_widest_line_disappears() {
        let mut with_line = super::super::rounding::tests::small_plate();
        with_line.values[0] = 0.02;
        with_line.count = 3;
        assert!(with_line.bevel_max().is_some());
        // New segments may leave the plan without a widest width: the line goes away.
        let mut without_line = with_line.clone();
        without_line.plan = None;
        let mut controls = Controls::from(&with_line);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let frame = |p: &Preview, controls: &mut Controls, events: Vec<egui::Event>| {
            card(&ctx, p, controls, events).1
        };
        let output = frame(&with_line, &mut controls, vec![]);
        let texts = painted(&output);
        assert!(texts.iter().any(|(t, _)| t.starts_with("Até")), "{texts:?}");
        let start = texts
            .iter()
            .find(|(t, _)| t == "3")
            .unwrap_or_else(|| panic!("Segmentos: {texts:?}"))
            .1;
        let press = egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &with_line,
            &mut controls,
            vec![egui::Event::PointerMoved(start), press],
        );
        // The drag starts with the line, then the line goes away under it.
        let mut reached = 0;
        for step in 1..=4 {
            let position = start + egui::vec2(step as f32 * 10., 0.);
            let p = if step == 1 { &with_line } else { &without_line };
            frame(p, &mut controls, vec![egui::Event::PointerMoved(position)]);
            if step == 1 {
                reached = controls.count;
            }
        }
        frame(
            &without_line,
            &mut controls,
            vec![egui::Event::PointerButton {
                pos: start + egui::vec2(40., 0.),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(reached > 3, "Segmentos did not follow the drag: {reached}");
        assert!(
            controls.count > reached,
            "Segmentos lost the drag when the line went away: {} after {reached}",
            controls.count
        );
    }

    /// Every text a frame painted, with the middle of where it sits.
    fn painted(output: &egui::FullOutput) -> Vec<(String, egui::Pos2)> {
        fn collect(shape: &egui::Shape, found: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(text) => found.push((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.size() * 0.5,
                )),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for shape in &output.shapes {
            collect(&shape.shape, &mut found);
        }
        found
    }
    /// One frame of the card of `p` in a window of its own, as the Properties panel draws it.
    fn card(
        ctx: &egui::Context,
        p: &Preview,
        controls: &mut Controls,
        events: Vec<egui::Event>,
    ) -> (Edit, egui::FullOutput) {
        card_as(ctx, p, controls, events, false)
    }
    /// `card`, as the last operation when `adjusting`.
    fn card_as(
        ctx: &egui::Context,
        p: &Preview,
        controls: &mut Controls,
        events: Vec<egui::Event>,
        adjusting: bool,
    ) -> (Edit, egui::FullOutput) {
        let mut edit = Edit::default();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320., 400.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    parameters_scope(ui, |ui| {
                        parameters(ui, p, controls, &mut edit, adjusting);
                    });
                });
            },
        );
        (edit, output)
    }
    fn click(ctx: &egui::Context, p: &Preview, controls: &mut Controls, at: egui::Pos2) -> Edit {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        card(
            ctx,
            p,
            controls,
            vec![egui::Event::PointerMoved(at), button(true)],
        );
        card(ctx, p, controls, vec![button(false)]).0
    }
    fn card_of(operation: Operation, selection: Components) -> Preview {
        let source = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
        let mut p = Preview::sample(source, selection, operation);
        p.started = true;
        p
    }
    fn whole() -> Components {
        Components {
            mode: Mode::Face,
            ids: vec![],
            through: false,
        }
    }

    /// One frame of the rows a card in preview draws under its fields, its refusal and the
    /// footer, as `mesh_preview_panel` draws them: what was asked and what was painted.
    fn refusal_card(
        ctx: &egui::Context,
        p: &Preview,
        controls: &mut Controls,
        events: Vec<egui::Event>,
    ) -> (Edit, Option<bool>, egui::FullOutput) {
        let mut edit = Edit::default();
        let mut action = None;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320., 500.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    parameters_scope(ui, |ui| {
                        parameters(ui, p, controls, &mut edit, false);
                    });
                    step_rows(ui, p, &mut edit);
                    refusal_rows(ui, p, true, controls, &mut edit);
                    action = footer(ui, p);
                });
            },
        );
        (edit, action, output)
    }
    fn press_and_release(
        ctx: &egui::Context,
        p: &Preview,
        controls: &mut Controls,
        at: egui::Pos2,
    ) -> (Edit, Option<bool>) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let (first, act, _) = refusal_card(
            ctx,
            p,
            controls,
            vec![egui::Event::PointerMoved(at), button(true)],
        );
        let (mut edit, action, _) = refusal_card(ctx, p, controls, vec![button(false)]);
        edit.changed |= first.changed;
        edit.ended |= first.ended;
        edit.used |= first.used;
        edit.whole_curve |= first.whole_curve;
        (edit, action.or(act))
    }

    #[test]
    fn a_step_shows_its_note_and_the_whole_curve_button_under_the_fields() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let p = super::super::rounding::tests::inner_arm();
        assert_eq!(p.error, None);
        let mut controls = Controls::from(&p);
        refusal_card(&ctx, &p, &mut controls, vec![]);
        let (_, _, output) = refusal_card(&ctx, &p, &mut controls, vec![]);
        let texts = painted(&output);
        let at = |label: &str| {
            texts
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("{label}: {texts:?}"))
                .1
        };
        let segments = at("Segmentos");
        let note = at("1 ponta termina em degrau: a borda volta para dentro depois dela.");
        let button = at("Selecionar a curva toda");
        let apply = at("Aplicar");
        assert!(segments.y < note.y && note.y < button.y && button.y < apply.y);
        // The button asks for the whole curve; it neither applies nor ends a gesture.
        let (edit, action) = press_and_release(&ctx, &p, &mut controls, button);
        assert_eq!(action, None);
        assert!(edit.whole_curve && !edit.changed && !edit.ended);
        // With the whole curve there is no step, no note and no button.
        let mut whole = p.clone();
        whole.select_whole_curve();
        whole.error = whole.bevel().err();
        assert_eq!(whole.error, None);
        refusal_card(&ctx, &whole, &mut controls, vec![]);
        let (_, _, output) = refusal_card(&ctx, &whole, &mut controls, vec![]);
        let texts = painted(&output);
        assert!(
            !texts
                .iter()
                .any(|(t, _)| t.contains("degrau") || t == "Selecionar a curva toda"),
            "{texts:?}"
        );
    }

    #[test]
    fn the_red_hint_sits_between_the_refusal_and_usar() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut p = super::super::rounding::tests::small_plate();
        p.values[0] = 0.3;
        p.error = p.bevel().err();
        assert!(p.keep_refusal());
        let hint = p.refusal_hint().expect("the refusal marks an edge");
        let mut controls = Controls::from(&p);
        refusal_card(&ctx, &p, &mut controls, vec![]);
        let (_, _, output) = refusal_card(&ctx, &p, &mut controls, vec![]);
        let texts = painted(&output);
        let at = |label: &str| {
            texts
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("{label}: {texts:?}"))
                .1
        };
        let refusal = at(p.error.as_deref().unwrap());
        let red = at(hint);
        let usar = texts
            .iter()
            .find(|(t, _)| t.starts_with("Usar "))
            .expect("a width passes")
            .1;
        assert!(refusal.y < red.y && red.y < usar.y);
        // No id in what the card says.
        assert!(!hint.chars().any(|c| c.is_ascii_digit()), "{hint}");
    }

    #[test]
    fn a_refused_bevel_stays_on_its_card_and_usar_previews_the_widest_width() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut p = super::super::rounding::tests::small_plate();
        let max = p.bevel_max().unwrap();
        let shown = super::super::rounding::written(max, p.width_step());
        p.values[0] = 0.15;
        p.error = p.bevel().err();
        let refusal = p.error.clone().expect("0,15 is past the room of the plate");
        // The numbers of the refusal have the decimal comma.
        assert!(!refusal.contains("0."), "{refusal}");
        assert!(
            p.keep_refusal(),
            "the end of the gesture keeps the card open"
        );
        let mut controls = Controls::from(&p);
        refusal_card(&ctx, &p, &mut controls, vec![]);
        let (_, _, output) = refusal_card(&ctx, &p, &mut controls, vec![]);
        let texts = painted(&output);
        let at = |label: &str| {
            texts
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("{label}: {texts:?}"))
                .1
        };
        // The field shows three decimals on a piece under 1, the widest width under it.
        at("0,150");
        at(&format!("Até {shown} nesta seleção."));
        at(&refusal);
        let usar = at(&format!("Usar {shown}"));
        // Aplicar is off while refused: a click does nothing.
        let (_, action) = press_and_release(&ctx, &p, &mut controls, at("Aplicar"));
        assert_eq!(action, None);
        // "Usar" puts the widest width in Largura and previews it, without applying.
        let (edit, action) = press_and_release(&ctx, &p, &mut controls, usar);
        assert_eq!(action, None);
        assert!(edit.changed && edit.used && !edit.ended && !edit.invalid);
        assert_eq!(controls.values[0], max);
        controls.apply(&mut p);
        p.error = p.bevel().err();
        assert_eq!(p.error, None);
        assert!(!p.holds_refusal() && p.blocked().is_none());
        // At the widest the line says so; no refusal, no button, and Aplicar applies.
        refusal_card(&ctx, &p, &mut controls, vec![]);
        let (_, _, output) = refusal_card(&ctx, &p, &mut controls, vec![]);
        let texts = painted(&output);
        assert!(
            texts
                .iter()
                .any(|(t, _)| *t == format!("No máximo desta seleção: {shown}.")),
            "{texts:?}"
        );
        assert!(
            !texts.iter().any(|(t, _)| t.starts_with("Usar")),
            "{texts:?}"
        );
        let apply = texts.iter().find(|(t, _)| t == "Aplicar").unwrap().1;
        let (_, action) = press_and_release(&ctx, &p, &mut controls, apply);
        assert_eq!(action, Some(true));
    }

    /// Clicks the field that shows `value` on the card, which takes the keyboard focus, as
    /// when the person types a width without pressing Enter.
    fn focus_field(ctx: &egui::Context, p: &Preview, controls: &mut Controls, value: &str) {
        refusal_card(ctx, p, controls, vec![]);
        let (_, _, output) = refusal_card(ctx, p, controls, vec![]);
        let texts = painted(&output);
        let field = texts
            .iter()
            .find(|(t, _)| t == value)
            .unwrap_or_else(|| panic!("{value}: {texts:?}"))
            .1;
        let (edit, action) = press_and_release(ctx, p, controls, field);
        assert!(action.is_none() && !edit.ended);
        refusal_card(ctx, p, controls, vec![]);
        assert!(
            ctx.memory(|m| m.focused()).is_some(),
            "{value} has the focus"
        );
    }

    #[test]
    fn a_click_on_the_card_that_takes_the_focus_of_largura_previews_without_applying() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        // An edit that ends on its own still applies the card in preview.
        let ended = Edit {
            ended: true,
            ..Default::default()
        };
        assert!(ended.applies(false, true, false));
        assert!(!ended.applies(true, true, false));
        // "Selecionar a curva toda" while Largura has the focus: the field ends its edit in the
        // same frame, and the card stays in preview.
        let p = super::super::rounding::tests::inner_arm();
        let mut controls = Controls::from(&p);
        let width = super::super::rounding::written(p.values[0], p.width_step());
        focus_field(&ctx, &p, &mut controls, &width);
        let (_, _, output) = refusal_card(&ctx, &p, &mut controls, vec![]);
        let button = painted(&output)
            .into_iter()
            .find(|(t, _)| t == "Selecionar a curva toda")
            .expect("the step note has its button")
            .1;
        let (edit, action) = press_and_release(&ctx, &p, &mut controls, button);
        assert_eq!(action, None);
        assert!(edit.whole_curve && edit.ended, "the field lost the focus");
        assert!(!edit.applies(false, true, false));
        assert!(edit.applies(false, true, true), "Enter still applies");
        // "Usar" on a refused width that is still being typed: the same.
        let mut p = super::super::rounding::tests::small_plate();
        let max = p.bevel_max().unwrap();
        let shown = super::super::rounding::written(max, p.width_step());
        p.values[0] = 0.15;
        p.error = p.bevel().err();
        assert!(p.keep_refusal());
        let mut controls = Controls::from(&p);
        focus_field(&ctx, &p, &mut controls, "0,150");
        let (_, _, output) = refusal_card(&ctx, &p, &mut controls, vec![]);
        let usar = painted(&output)
            .into_iter()
            .find(|(t, _)| *t == format!("Usar {shown}"))
            .expect("a width passes")
            .1;
        let (edit, action) = press_and_release(&ctx, &p, &mut controls, usar);
        assert_eq!(action, None);
        assert!(
            edit.used && edit.changed && edit.ended,
            "the field lost the focus"
        );
        assert_eq!(controls.values[0], max);
        assert!(!edit.applies(false, true, false));
    }

    #[test]
    fn a_refusal_without_a_width_that_passes_has_no_usar_and_no_widest_line() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut p = super::super::rounding::tests::small_plate();
        p.plan = None;
        p.values[0] = 0.05;
        p.error = Some("O arredondamento não fecha nesta ponta com esta largura nem com uma menor. Selecione também a aresta vizinha nessa ponta, para as duas se juntarem na quina.".into());
        let mut controls = Controls::from(&p);
        refusal_card(&ctx, &p, &mut controls, vec![]);
        let (_, _, output) = refusal_card(&ctx, &p, &mut controls, vec![]);
        let texts: Vec<String> = painted(&output).into_iter().map(|(t, _)| t).collect();
        assert!(texts.iter().any(|t| t == "0,050"), "{texts:?}");
        assert!(
            !texts
                .iter()
                .any(|t| t.starts_with("Usar") || t.starts_with("Até")),
            "{texts:?}"
        );
        assert!(p.blocked().is_some());
    }

    #[test]
    fn the_merge_card_shows_its_reach_and_what_the_preview_welds() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut p = card_of(Operation::MergeDistance, whole());
        p.merged = Some((6, 4));
        let mut controls = Controls::from(&p);
        let texts = |p: &Preview, controls: &mut Controls| -> Vec<String> {
            card(&ctx, p, controls, vec![]);
            let (_, output) = card(&ctx, p, controls, vec![]);
            painted(&output).into_iter().map(|(text, _)| text).collect()
        };
        let shown = texts(&p, &mut controls);
        for text in [
            "Distância",
            "0,010",
            "Alcance",
            "Peça inteira",
            "6 vértices viram 2",
            "Vértices mais próximos que a distância se juntam no meio deles. Sem seleção, vale para a peça inteira.",
        ] {
            assert!(shown.iter().any(|t| t == text), "{text}: {shown:?}");
        }
        // With a selection the reach is its vertices; a refusal takes the count away.
        p.selection.ids = vec![p.source.data().faces[0].id];
        p.error = Some("Recusada.".into());
        let shown = texts(&p, &mut controls);
        assert!(
            shown.iter().any(|t| t == "Vértices selecionados"),
            "{shown:?}"
        );
        assert!(!shown.iter().any(|t| t.contains("viram")), "{shown:?}");
        // Applied, the last operation tells what it welded.
        p.error = None;
        p.started = false;
        let (_, output) = card_as(&ctx, &p, &mut controls, vec![], true);
        assert!(
            painted(&output)
                .iter()
                .any(|(text, _)| text == "6 vértices mesclados em 2")
        );
    }

    #[test]
    fn the_mirror_card_changes_axis_and_weld_with_one_click_each() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        // The cube is centred on its pivot, across the plane: the card opens with the weld off.
        let mut p = card_of(Operation::Mirror, whole());
        let mut controls = Controls::from(&p);
        card(&ctx, &p, &mut controls, vec![]);
        let (_, output) = card(&ctx, &p, &mut controls, vec![]);
        assert!(painted(&output).iter().any(|(text, _)| text == "Desligado"));
        // As it opens on a piece on one side of the plane.
        p.weld = true;
        let mut controls = Controls::from(&p);
        card(&ctx, &p, &mut controls, vec![]);
        let (edit, output) = card(&ctx, &p, &mut controls, vec![]);
        assert!(!edit.changed && !edit.ended);
        let shown = painted(&output);
        let at = |label: &str| {
            shown
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("{label}: {shown:?}"))
                .1
        };
        for text in [
            "Eixo",
            "X",
            "Y",
            "Z",
            "Soldar no plano",
            "Ligado",
            "Cria a outra metade do outro lado do pivô da peça. Com a solda, os vértices sobre o plano juntam as duas metades numa peça fechada. A cópia divide a pintura com o original.",
        ] {
            at(text);
        }
        let edit = click(&ctx, &p, &mut controls, at("Y"));
        assert!(controls.axis == mirror::Axis::Y);
        // One click is a whole edit: the preview follows, and the card decides when to apply.
        assert!(edit.changed && edit.ended && !edit.invalid);
        // The switch sits at the left of its state.
        let edit = click(&ctx, &p, &mut controls, at("Ligado") - egui::vec2(40., 0.));
        assert!(!controls.weld);
        assert!(edit.changed && edit.ended);
        let (_, output) = card(&ctx, &p, &mut controls, vec![]);
        assert!(painted(&output).iter().any(|(text, _)| text == "Desligado"));
        let mut applied = p.clone();
        controls.apply(&mut applied);
        assert!(applied.axis == mirror::Axis::Y && !applied.weld);
    }

    /// Choosing an axis never brings the refusal of a weld nobody asked for: a weld still as
    /// the card gave it follows the new axis, and one the person chose stays as chosen.
    #[test]
    fn the_mirror_weld_follows_the_axis_until_the_person_chooses_it() {
        // Half a model along Y: the pivot on the border where the halves meet, the piece
        // across the planes of X and Z.
        let mut p = card_of(Operation::Mirror, whole());
        p.original.transform.pivot = [0., -0.5, 0.];
        let choose = |p: &mut Preview, axis: mirror::Axis, weld: Option<bool>| {
            let mut controls = Controls::from(&*p);
            controls.axis = axis;
            controls.weld = weld.unwrap_or(controls.weld);
            controls.apply(p);
            p.weld
        };
        // What the preview asks of the core, as `reshape` does.
        let mirrored = |p: &Preview| {
            let pivot = p.original.transform.pivot[p.axis as usize];
            oxy_core::studio::mesh::mirror_about(&p.source, p.axis, p.weld, pivot)
        };
        // As the card opens on X, across the piece.
        assert!(!p.weld);
        assert!(choose(&mut p, mirror::Axis::Y, None));
        assert!(mirrored(&p).is_ok());
        assert!(!choose(&mut p, mirror::Axis::Z, None));
        assert!(mirrored(&p).is_ok());
        // Asked for across the piece, the weld stays on other axes too, and is refused there
        // with what to do.
        assert!(choose(&mut p, mirror::Axis::Z, Some(true)));
        assert!(choose(&mut p, mirror::Axis::X, None));
        let refused = mirrored(&p).err().unwrap();
        assert!(refused.contains("desligue a solda"), "{refused}");
        assert!(choose(&mut p, mirror::Axis::Y, None));
        // Turned off where it would hold, it stays off.
        assert!(!choose(&mut p, mirror::Axis::Y, Some(false)));
        assert!(!choose(&mut p, mirror::Axis::X, None));
        // The other cards never read it.
        let mut thick = card_of(Operation::Solidify, whole());
        thick.weld = false;
        assert!(!choose(&mut thick, mirror::Axis::Y, None));
    }

    #[test]
    fn the_thickness_card_takes_any_number_and_explains_its_sign() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let p = card_of(
            Operation::Solidify,
            Components {
                mode: Mode::Object,
                ..whole()
            },
        );
        let mut controls = Controls::from(&p);
        card(&ctx, &p, &mut controls, vec![]);
        let (_, output) = card(&ctx, &p, &mut controls, vec![]);
        let shown = painted(&output);
        for text in [
            "Espessura",
            "0,05",
            "Transforma uma superfície aberta numa peça com paredes. Valor positivo cresce para dentro; negativo, para fora. No modo Objeto vale para a peça inteira.",
        ] {
            assert!(shown.iter().any(|(t, _)| t == text), "{text}: {shown:?}");
        }
        // Dragged to the left the thickness goes below zero: the piece grows outwards.
        let start = shown.iter().find(|(t, _)| t == "0,05").unwrap().1;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        card(
            &ctx,
            &p,
            &mut controls,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        let mut changed = false;
        for step in 1..=6 {
            let position = start - egui::vec2(step as f32 * 15., 0.);
            let (edit, _) = card(
                &ctx,
                &p,
                &mut controls,
                vec![egui::Event::PointerMoved(position)],
            );
            changed |= edit.changed;
            // A drag in progress never ends the edit.
            assert!(!edit.ended);
        }
        let end = start - egui::vec2(90., 0.);
        let (edit, _) = card(&ctx, &p, &mut controls, vec![button(end, false)]);
        assert!(changed && edit.ended);
        assert!(controls.values[0] < 0., "{}", controls.values[0]);
    }

    #[test]
    fn drawing_controls_does_not_copy_or_change_preview_payload() {
        fn copy_type<T: Copy>(_: &T) {}
        let p = preview();
        let original = p.original.clone();
        let initial = Controls::from(&p);
        copy_type(&initial);
        assert!(std::mem::size_of::<Controls>() <= 32);
        let mut controls = initial;
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut edit = Edit::default();
                    parameters(ui, &p, &mut controls, &mut edit, true);
                    assert!(!edit.changed);
                });
            });
        }
        assert!(controls == initial);
        assert_eq!(p.original, original);
        let mut candidate = p.clone();
        controls.values = [0.7, 0., 0.];
        controls.apply(&mut candidate);
        assert_eq!(candidate.values, [0.7, 0., 0.]);
        assert_eq!(candidate.source.revision(), p.source.revision());
        assert_eq!(candidate.selection, p.selection);
        assert_eq!(candidate.original, original);
    }
    /// A move of one vertex of a 1 m plate of 8 by 8 quads, with the edição proporcional on.
    fn proportional_move() -> Preview {
        let parameters = primitives::Parameters {
            plane_divisions: [8, 8],
            ..Default::default()
        };
        let source = primitives::generate(Primitive::Plane, 8, parameters).unwrap();
        let centre = source
            .data()
            .vertices
            .iter()
            .find(|v| Vec3::from(v.position).length() < 1e-6)
            .unwrap()
            .id;
        let selection = Components {
            mode: Mode::Vertex,
            ids: vec![centre],
            through: false,
        };
        let mut p = Preview::sample(source, selection, Operation::Transform(Gizmo::Move));
        p.started = true;
        p.set_proportional(
            true,
            Reach {
                radius: 0.3,
                falloff: Falloff::Smooth,
                connected: true,
            },
        );
        p
    }
    #[test]
    fn controls_carry_the_proportional_setting_flat_and_small() {
        assert!(std::mem::size_of::<Controls>() <= 32);
        let mut p = proportional_move();
        let mut controls = Controls::from(&p);
        assert!(controls.prop_on && controls.prop_radius == 0.3);
        assert!(controls.prop_connected && controls.prop_falloff == Falloff::Smooth);
        let before = p.proportional_weights().unwrap().affected();
        // Applying what did not change computes nothing again and skips no preview.
        p.previous = [0.; 3];
        controls.apply(&mut p);
        assert_eq!(p.previous, [0.; 3]);
        controls.prop_radius = 0.45;
        controls.prop_falloff = Falloff::Sharp;
        controls.apply(&mut p);
        assert_eq!(p.proportional.reach.radius, 0.45);
        assert_eq!(p.proportional.reach.falloff, Falloff::Sharp);
        assert!(p.proportional_weights().unwrap().affected() > before);
        assert!(
            p.previous[0].is_nan(),
            "the next preview must not be skipped"
        );
        // Off, the weights are not used, and the plain cards keep theirs untouched.
        controls.prop_on = false;
        controls.apply(&mut p);
        assert!(p.proportional_weights().is_none());
        let mut mirror = card_of(Operation::Mirror, whole());
        Controls::from(&mirror).apply(&mut mirror);
        assert!(!mirror.proportional.on);
    }
    #[test]
    fn the_transform_card_shows_the_proportional_rows_and_what_moved() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let p = proportional_move();
        let moved = p.proportional_weights().unwrap().affected();
        let mut controls = Controls::from(&p);
        card(&ctx, &p, &mut controls, vec![]);
        let (edit, output) = card(&ctx, &p, &mut controls, vec![]);
        assert!(!edit.changed);
        let shown: Vec<String> = painted(&output).into_iter().map(|(t, _)| t).collect();
        for text in [
            "Deslocamento",
            "Proporcional",
            "Ligada",
            "Raio",
            "Forma",
            "Suave",
            "Só a parte ligada",
            "Ligado",
            // The field writes the radius as the ring and the status line do.
            "0,30 m",
            &format!("Proporcional · raio 0,30 m · moveu também {moved} pontos"),
        ] {
            assert!(shown.iter().any(|t| t == text), "{text}: {shown:?}");
        }
        // Started in a ready view, the card names it; folds around the selection are said.
        let mut framed = p.clone();
        framed.proportional.view_name = Some("Frente");
        framed.values = [0., 0.2, 0.];
        let lifted = framed.transform_mesh(Gizmo::Move);
        framed.note_transform(&lifted);
        let mut controls = Controls::from(&framed);
        card(&ctx, &framed, &mut controls, vec![]);
        let (_, output) = card(&ctx, &framed, &mut controls, vec![]);
        let shown: Vec<String> = painted(&output).into_iter().map(|(t, _)| t).collect();
        assert!(
            shown
                .iter()
                .any(|t| t == "Na vista Frente, o raio mede como a vista vê."),
            "{shown:?}"
        );
        assert!(
            shown.iter().any(|t| t.contains("ficaram dobradas")),
            "{shown:?}"
        );
        // Off, only the switch is left.
        let mut plain = p.clone();
        plain.set_proportional(false, plain.proportional.reach);
        let mut controls = Controls::from(&plain);
        card(&ctx, &plain, &mut controls, vec![]);
        let (_, output) = card(&ctx, &plain, &mut controls, vec![]);
        let shown: Vec<String> = painted(&output).into_iter().map(|(t, _)| t).collect();
        assert!(shown.iter().any(|t| t == "Desligada"), "{shown:?}");
        assert!(
            !shown.iter().any(|t| t == "Raio" || t == "Forma"),
            "{shown:?}"
        );
    }

    /// The title of the last operation is whole in the Properties as they open, whatever the
    /// operation.
    #[test]
    fn the_titles_of_the_cards_are_whole() {
        for (what, name, trailing) in [
            (LAST_OPERATION, "Mover componentes", ""),
            (LAST_OPERATION, "Escalar componentes", ""),
            (LAST_OPERATION, "Espelhar geometria", ""),
            (LAST_OPERATION, "Mesclar por distância", ""),
            ("Nova forma · ", "Cubo chanfrado", "Em prévia"),
            ("Ajustar forma · ", "Cubo chanfrado", "Em prévia"),
        ] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1920., 1001.),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                crate::widgets::properties_panel(ctx, |ui| {
                    let icon = crate::icons::Icon::Extrude;
                    let title = small_title(what, name);
                    crate::widgets::panel_card(ui, icon, title, trailing, false, |_| {});
                });
            });
            let whole = format!("{what}{name}");
            let shown = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == whole => Some(text),
                    _ => None,
                });
            let galley = &shown.expect(name).galley;
            assert!(!galley.elided, "{name}: {:?}", galley.size());
        }
    }

    /// Aplicar waits for the larger copy of the texture to be allowed.
    #[test]
    fn aplicar_waits_for_the_larger_copy() {
        let mut p = preview();
        p.started = true;
        p.needs_space = true;
        for allowed in [false, true] {
            p.allow_expansion = allowed;
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx);
            let mut asked = None;
            let mut frame = |events: Vec<egui::Event>| {
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_max_width(256.);
                        asked = asked.or(footer(ui, &p));
                    });
                })
            };
            let output = frame(vec![]);
            let texts = painted(&output);
            let (_, at) = texts
                .iter()
                .find(|(t, _)| t.starts_with("Aplicar"))
                .unwrap();
            let button = |pressed| egui::Event::PointerButton {
                pos: *at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(*at)]);
            frame(vec![button(true)]);
            frame(vec![button(false)]);
            assert_eq!(asked, allowed.then_some(true));
        }
    }
}
