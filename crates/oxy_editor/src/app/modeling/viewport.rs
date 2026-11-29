use super::*;
use oxy_core::scene_view::SceneView;
use oxy_render::{
    ScenePicker,
    collider_debug::{project, segment_distance},
};
mod interaction;

/// Fold lines drawn and visibility rays one frame may spend, shared among those lines. Past this
/// the dashes are only noise and cost more to tessellate than the model they sit on.
const FOLD_RAYS: usize = 1024;
/// The most rays one line gets.
const FOLD_PIECES: usize = 12;
/// How many pieces, one ray each, every one of `lines` lines is tested in.
fn fold_pieces(lines: usize) -> usize {
    (FOLD_RAYS / lines.max(1)).clamp(1, FOLD_PIECES)
}

/// The radius of the red dot on a vertex that a refused Arredondar marks.
const MARK_RADIUS: f32 = 4.5;
/// How strong the red of a refused Arredondar stays behind other geometry.
const HIDDEN_MARK: f32 = 0.35;

/// Two candidates this close on the screen are on the same pixels.
const SAME_PIXEL: f32 = 0.05;
/// Shorter than this on the screen an edge is seen end-on, and has no pixels to click.
const END_ON: f32 = 0.1;

/// The candidate closest to the pointer. In an orthographic view what is behind lands on the
/// very pixels of what is in front, and its ray can slip past the edge of the piece by rounding,
/// so on the same pixels the nearer one wins, whatever order they come in.
pub(super) struct Nearest<T> {
    reach: f32,
    orthographic: bool,
    best: Option<(f32, Pos2, f64, T)>,
}
impl<T> Nearest<T> {
    pub(super) fn new(reach: f32, orthographic: bool) -> Self {
        Self {
            reach,
            orthographic,
            best: None,
        }
    }
    /// Whether a candidate `distance` from the pointer, drawn `at` and `depth` deep, wins.
    pub(super) fn beats(&self, distance: f32, at: Pos2, depth: f64) -> bool {
        match &self.best {
            Some((_, best_at, best_depth, _))
                if self.orthographic && best_at.distance(at) < SAME_PIXEL =>
            {
                depth < *best_depth
            }
            Some((nearest, ..)) => distance < *nearest,
            None => distance < self.reach,
        }
    }
    pub(super) fn take(&mut self, distance: f32, at: Pos2, depth: f64, value: T) {
        self.best = Some((distance, at, depth, value));
    }
    pub(super) fn into_value(self) -> Option<T> {
        self.best.map(|(.., value)| value)
    }
}

pub(super) fn plane(
    camera: &CameraState,
    rect: Rect,
    p: Pos2,
    origin: Vec3,
    normal: Vec3,
) -> Option<Vec3> {
    let (a, d) = camera.ray(
        [rect.width().max(1.) as u32, rect.height().max(1.) as u32],
        [p.x - rect.min.x, p.y - rect.min.y],
    );
    let denominator = d.dot(normal);
    if denominator.abs() < 1e-6 {
        return None;
    }
    let t = (origin - a).dot(normal) / denominator;
    (t >= 0.).then_some(a + d * t)
}
impl Editor {
    pub(crate) fn mesh_viewport(
        &mut self,
        ui: &mut egui::Ui,
        scene: &Scene,
        rect: Rect,
        response: &egui::Response,
    ) -> bool {
        self.mesh_component_interaction(ui, scene, rect, response)
    }
    /// Dashed line along the fold of each selected face. A part behind other geometry stays
    /// hidden unless the selection goes through it; the test runs per piece, so a line that a
    /// neighbour covers halfway is cut there.
    fn draw_fold_lines(
        &self,
        ui: &egui::Ui,
        view: &SceneView,
        rect: Rect,
        mesh: &EditableMesh,
        world: Mat4,
    ) {
        if self.selected_folds(mesh) == 0 {
            return;
        }
        let segments: Vec<[Vec3; 2]> = self
            .modeling
            .selection
            .ids
            .iter()
            .filter(|id| mesh.prepared().folded.contains(id))
            .flat_map(|&face| mesh.fold_segments(face))
            .take(FOLD_RAYS)
            .filter_map(|[a, b]| Some([mesh.position(a)?, mesh.position(b)?]))
            .map(|ends| ends.map(|p| world.transform_point3(p)))
            .collect();
        let pieces = fold_pieces(segments.len());
        let visible = self.sight(view, rect, !self.modeling.selection.through);
        let painter = ui.painter_at(rect);
        let stroke = egui::Stroke::new(1.6, crate::theme::FOLD_LINE);
        let flush = |run: &mut Vec<Pos2>| {
            if run.len() > 1 {
                painter.add(egui::Shape::dashed_line(run.as_slice(), stroke, 7., 5.));
            }
            run.clear();
        };
        let mut run = Vec::new();
        for [from, to] in segments {
            for piece in 0..pieces {
                let along = |t: f32| from.lerp(to, (piece as f32 + t) / pieces as f32);
                let start = project(&self.camera, rect, along(0.));
                let end = project(&self.camera, rect, along(1.));
                match start.zip(end).filter(|_| visible(along(0.5))) {
                    Some((start, end)) => {
                        if run.is_empty() {
                            run.push(start);
                        }
                        run.push(end);
                    }
                    None => flush(&mut run),
                }
            }
            flush(&mut run);
        }
    }
    /// Whether a point of the scene in world space is in sight of the camera, not behind other
    /// geometry: the test of the fold lines. Every point is when `test` is false.
    fn sight<'v>(
        &'v self,
        view: &'v SceneView<'_>,
        rect: Rect,
        test: bool,
    ) -> impl Fn(Vec3) -> bool + 'v {
        let picker = test.then(|| ScenePicker::from_view(view));
        let size = [rect.width().max(1.) as u32, rect.height().max(1.) as u32];
        move |point: Vec3| {
            let Some(picker) = &picker else {
                return true;
            };
            let Some(pixel) = project(&self.camera, rect, point) else {
                return false;
            };
            let (origin, direction) = self
                .camera
                .ray(size, [pixel.x - rect.min.x, pixel.y - rect.min.y]);
            let depth = (point - origin).dot(direction);
            picker.ray(origin, direction).is_none_or(|hit| {
                if view.scene.kind == SceneKind::TwoD {
                    self.selected.as_ref() == Some(&hit.entity)
                } else {
                    hit.distance >= depth - self.camera.ray_tolerance(depth)
                }
            })
        }
    }
    /// The refusal of an Arredondar in red over its source, as Desenhar curva marks what is
    /// wrong: the edge or vertex that blocks and what it would reach, 3 px wide, with the
    /// vertex it would reach as a full dot. Parts behind other geometry are fainter, by the
    /// test of the fold lines.
    fn draw_bevel_refusal(&self, ui: &egui::Ui, view: &SceneView, rect: Rect) {
        let Some(p) = self.modeling.preview.as_ref() else {
            return;
        };
        let Some(marks) = p.refusal_marks() else {
            return;
        };
        let world = p.world;
        let visible = self.sight(view, rect, true);
        let painter = ui.painter_at(rect);
        let color = |seen: bool| {
            if seen {
                crate::theme::CURVE_ERROR
            } else {
                crate::theme::CURVE_ERROR.gamma_multiply(HIDDEN_MARK)
            }
        };
        let pieces = fold_pieces(marks.edges.len());
        for [from, to] in &marks.edges {
            let (from, to) = (world.transform_point3(*from), world.transform_point3(*to));
            for piece in 0..pieces {
                let along = |t: f32| from.lerp(to, (piece as f32 + t) / pieces as f32);
                let (Some(start), Some(end)) = (
                    project(&self.camera, rect, along(0.)),
                    project(&self.camera, rect, along(1.)),
                ) else {
                    continue;
                };
                let stroke = egui::Stroke::new(3., color(visible(along(0.5))));
                painter.line_segment([start, end], stroke);
            }
        }
        for point in &marks.points {
            let point = world.transform_point3(*point);
            if let Some(at) = project(&self.camera, rect, point) {
                painter.circle_filled(at, MARK_RADIUS, color(visible(point)));
            }
        }
    }
    fn mesh_gizmo(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        mesh: &EditableMesh,
        world: Mat4,
    ) -> bool {
        if self.direct_topology_gizmo(ui, rect) {
            return true;
        }
        let ids = self.modeling.selection.vertices(mesh);
        if ids.is_empty() {
            return false;
        }
        if self
            .modeling
            .preview
            .as_ref()
            .is_some_and(|p| !matches!(p.operation, Operation::Transform(_)))
        {
            return false;
        }
        let center = self.modeling.preview.as_ref().map_or_else(
            || ids.iter().filter_map(|id| mesh.position(*id)).sum::<Vec3>() / ids.len() as f32,
            |p| p.center,
        );
        let center_world = world.transform_point3(center);
        let Some(origin) = project(&self.camera, rect, center_world) else {
            return false;
        };
        let global = self
            .modeling
            .preview
            .as_ref()
            .map_or(self.modeling.global, |p| p.global);
        let tool = self
            .modeling
            .preview
            .as_ref()
            .and_then(|p| {
                if let Operation::Transform(t) = p.operation {
                    Some(t)
                } else {
                    None
                }
            })
            .unwrap_or(self.transform_ui.gizmo);
        let pressed = ui.input(|i| {
            i.pointer
                .primary_pressed()
                .then_some(!i.modifiers.ctrl)
                .filter(|v| *v)
                .is_some()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        let mut owned = false;
        let axes = if self.scene().kind == SceneKind::TwoD {
            2
        } else {
            3
        };
        for axis in 0..=axes {
            let uniform = axis == axes;
            if uniform && tool != Gizmo::Scale {
                continue;
            }
            let local_axis = if uniform {
                Vec3::ZERO
            } else {
                [Vec3::X, Vec3::Y, Vec3::Z][axis]
            };
            let world_axis = if global {
                local_axis
            } else {
                world.transform_vector3(local_axis)
            };
            let projected = project(&self.camera, rect, center_world + world_axis)
                .map_or(Vec2::ZERO, |p| p - origin);
            // Along an orthographic view an axis can still turn the selection. Nudged off it, the
            // normal of a drag plane would lie almost in the ray and throw the selection away.
            let along_view = !uniform
                && (self.camera.along_orthographic_view(world_axis)
                    || (!self.camera.orthographic_3d() && projected.length() < 0.5));
            if along_view && !(self.camera.orthographic_3d() && tool == Gizmo::Rotate) {
                continue;
            }
            let direction = if uniform || along_view {
                Vec2::new(0.7, -0.7)
            } else {
                self.camera
                    .orthographic_axis_direction(world_axis)
                    .map_or(projected, Vec2::from)
                    .normalized()
            };
            let endpoint = if uniform {
                origin
            } else {
                origin + direction * (60. + axis as f32 * 7.)
            };
            let color = if uniform {
                Color32::WHITE
            } else {
                [
                    crate::theme::AXIS_X,
                    crate::theme::AXIS_Y,
                    crate::theme::AXIS_Z,
                ][axis]
            };
            ui.painter_at(rect)
                .line_segment([origin, endpoint], egui::Stroke::new(2., color));
            ui.painter_at(rect).rect_filled(
                Rect::from_center_size(endpoint, Vec2::splat(9.)),
                1.,
                color,
            );
            if !uniform {
                ui.painter_at(rect).text(
                    endpoint + Vec2::new(7., -7.),
                    egui::Align2::LEFT_BOTTOM,
                    ["X", "Y", "Z"][axis],
                    egui::FontId::proportional(12.),
                    color,
                );
            }
            let handle = Rect::from_center_size(endpoint, Vec2::splat(20.));
            let response = ui.interact(handle, ui.id().with(("mesh_axis", axis)), Sense::drag());
            let response = response.on_hover_text(if uniform {
                "Escala uniforme. Alt exige escolher uma alça de eixo."
            } else {
                "Arraste neste eixo; soltar aplica. Esc cancela o gesto inteiro."
            });
            if let Some(p) = pressed.filter(|p| {
                handle.contains(*p)
                    && response.contains_pointer()
                    && self.viewport_free_at(rect, *p)
            }) {
                owned = true;
                if uniform && ui.input(|i| i.modifiers.alt) {
                    self.warn("Alt em Escalar exige escolher a alça X, Y ou Z.");
                    continue;
                }
                self.begin_mesh_operation(Operation::Transform(tool));
                let (eye, view) = self.camera.ray(
                    [rect.width() as u32, rect.height() as u32],
                    [(origin.x - rect.min.x), (origin.y - rect.min.y)],
                );
                let _ = eye;
                let axis_unit = world_axis.normalize_or_zero();
                let normal = if uniform || along_view {
                    view
                } else {
                    (view - axis_unit * view.dot(axis_unit)).normalize_or_zero()
                };
                if let Some(start_world) = plane(&self.camera, rect, p, center_world, normal)
                    && let Some(preview) = &mut self.modeling.preview
                {
                    preview.drag = Some(Drag {
                        axis: (!uniform).then_some(axis),
                        start: p,
                        direction,
                        base: preview.values,
                        plane_origin: center_world,
                        plane_normal: normal,
                        world_axis,
                        start_world,
                    });
                }
            }
        }
        let mut release = false;
        if let Some(preview) = self.modeling.preview.as_mut()
            && let Some(drag) = &preview.drag
            && let Some(p) = ui.input(|i| i.pointer.latest_pos())
        {
            owned = true;
            let amount = (p - drag.start).dot(drag.direction);
            let axis = drag.axis.unwrap_or(0);
            match tool {
                Gizmo::Move => {
                    if let Some(hit) =
                        plane(&self.camera, rect, p, drag.plane_origin, drag.plane_normal)
                    {
                        let mut distance = (hit - drag.start_world).dot(drag.world_axis)
                            / drag.world_axis.length_squared().max(1e-12);
                        if self.view.snap_grid && !ui.input(|i| i.modifiers.alt) {
                            distance =
                                (distance / self.view.grid_size).round() * self.view.grid_size;
                        }
                        preview.values[axis] = drag.base[axis] + distance;
                    }
                }
                Gizmo::Rotate => preview.values[axis] = drag.base[axis] + amount * 0.7,
                Gizmo::Scale => {
                    let factor = (amount * 0.01).exp();
                    if drag.axis.is_none() {
                        if !ui.input(|i| i.modifiers.alt) {
                            preview.values = drag.base.map(|v| v * factor);
                        }
                    } else {
                        preview.values[axis] = drag.base[axis] * factor;
                    }
                }
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                release = true;
                preview.drag = None;
            }
        }
        if owned {
            self.update_mesh_preview();
        }
        if release {
            self.confirm_mesh_operation();
        }
        owned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Pos2 = Pos2::new(100., 100.);

    #[test]
    fn on_the_same_pixels_the_nearer_candidate_wins_in_either_order() {
        for order in [
            [(0.9, "atrás"), (0.2, "frente")],
            [(0.2, "frente"), (0.9, "atrás")],
        ] {
            let mut nearest = Nearest::new(10., true);
            for (depth, name) in order {
                // Rounding can put the one behind a hair closer to the pointer.
                let distance = if name == "atrás" { 3. } else { 3.00001 };
                if nearest.beats(distance, AT, depth) {
                    nearest.take(distance, AT, depth, name);
                }
            }
            assert_eq!(nearest.into_value(), Some("frente"));
        }
    }

    #[test]
    fn apart_on_the_screen_or_in_perspective_the_pointer_decides() {
        let mut orthographic = Nearest::new(10., true);
        orthographic.take(4., AT, 0.2, "frente");
        assert!(orthographic.beats(3., AT + Vec2::new(5., 0.), 0.9));
        assert!(!orthographic.beats(5., AT + Vec2::new(5., 0.), 0.1));

        let mut perspective = Nearest::new(10., false);
        perspective.take(3., AT, 0.9, "atrás");
        assert!(!perspective.beats(4., AT, 0.2));
        assert!(perspective.beats(2., AT, 1.));

        assert!(!Nearest::<&str>::new(10., true).beats(10., AT, 0.));
    }

    #[test]
    fn fold_lines_never_cost_more_rays_than_the_budget() {
        for lines in 1..=FOLD_RAYS {
            let pieces = fold_pieces(lines);
            assert!((1..=FOLD_PIECES).contains(&pieces), "{lines}");
            assert!(lines * pieces <= FOLD_RAYS, "{lines}");
        }
        assert_eq!(fold_pieces(0), FOLD_PIECES);
    }
}
