use super::PaintTool;
use crate::app::Editor;
use egui::{Rect, Vec2};
use oxy_core::{
    document::Scene,
    geometry::{ComponentId, EditableMesh, Triangle, selection::Mode},
};
use oxy_render::{CameraState, ScenePicker};

/// The triangles of `faces` that the piece does not cover.
fn visible_triangles<'a>(
    mesh: &'a EditableMesh,
    faces: &std::collections::HashSet<ComponentId>,
    world: glam::Mat4,
    picker: &ScenePicker,
    camera: &CameraState,
    rect: Rect,
) -> Vec<&'a Triangle> {
    let size = [rect.width().max(1.) as u32, rect.height().max(1.) as u32];
    triangles_shown(mesh, faces, |p| {
        let p = world.transform_point3(p);
        oxy_render::collider_debug::project(camera, rect, p).is_some_and(|pixel| {
            let (origin, direction) =
                camera.ray(size, [pixel.x - rect.min.x, pixel.y - rect.min.y]);
            let depth = (p - origin).dot(direction);
            picker
                .ray(origin, direction)
                .is_none_or(|hit| hit.distance >= depth - camera.ray_tolerance(depth))
        })
    })
}

/// The triangles of `faces` at whose point `shows` says yes. A flat face is one point, the middle
/// of its corners, because this runs every frame over everything selected. A folded face is one
/// point per triangle: the middle of its corners is off its surface.
fn triangles_shown<'a>(
    mesh: &'a EditableMesh,
    faces: &std::collections::HashSet<ComponentId>,
    mut shows: impl FnMut(glam::Vec3) -> bool,
) -> Vec<&'a Triangle> {
    let mut flat = std::collections::HashMap::new();
    mesh.prepared()
        .triangles
        .iter()
        .filter(|t| faces.contains(&t.face))
        .filter(|t| {
            if mesh.prepared().folded.contains(&t.face) {
                let [a, b, c] = mesh.triangle_points(t);
                return shows((a + b + c) / 3.);
            }
            *flat.entry(t.face).or_insert_with(|| {
                let corners = &mesh.face(t.face).expect("The triangle's face").corners;
                let sum = corners
                    .iter()
                    .filter_map(|c| mesh.position(c.vertex))
                    .sum::<glam::Vec3>();
                shows(sum / corners.len() as f32)
            })
        })
        .collect()
}

/// The faces of `mesh` on the image drawn in `rect`: the edges of every face as thin lines, and
/// the faces of `lit` outlined and filled in `color`. What the Pintura and the UV tabs show of
/// the UV islands.
pub(super) fn draw_faces(
    painter: &egui::Painter,
    rect: Rect,
    mesh: &EditableMesh,
    lit: &std::collections::HashSet<ComponentId>,
    color: egui::Color32,
) {
    let point = |uv: [f32; 2]| rect.min + Vec2::from(uv) * rect.size();
    for face in &mesh.data().faces {
        let active = lit.contains(&face.id);
        for (a, b) in face
            .corners
            .iter()
            .zip(face.corners.iter().cycle().skip(1))
            .take(face.corners.len())
        {
            painter.line_segment(
                [point(a.uv), point(b.uv)],
                egui::Stroke::new(
                    if active { 2. } else { 1. },
                    if active {
                        color
                    } else {
                        crate::theme::ACCENT_BRIGHT.gamma_multiply(0.55)
                    },
                ),
            );
        }
    }
    if lit.is_empty() {
        return;
    }
    for t in mesh
        .prepared()
        .triangles
        .iter()
        .filter(|t| lit.contains(&t.face))
    {
        let face = mesh.face(t.face).unwrap();
        painter.add(egui::Shape::convex_polygon(
            t.corners.map(|i| point(face.corners[i].uv)).to_vec(),
            color.gamma_multiply(0.18),
            egui::Stroke::NONE,
        ));
    }
}

impl Editor {
    pub(crate) fn paint_selecting(&self) -> bool {
        self.studio.tool == PaintTool::Select
    }
    /// The next stamp of the stroke does not connect to the last one.
    pub(crate) fn end_stroke_line(&mut self) {
        self.studio.last_pixel = None;
        self.studio.last_hit = None;
    }
    pub(crate) fn select_paint_face(&mut self, face: Option<u32>, uv: [f32; 2], toggle: bool) {
        let Ok(mesh) = self.model_source() else {
            return;
        };
        let face = face.or_else(|| {
            oxy_core::geometry::uv::pick(&mesh, glam::Vec2::from(uv), &self.mesh_components().ids)
        });
        self.select_mesh_face(face, toggle);
    }
    /// The UV islands of `mesh` over the image drawn in `rect`, cut to `clip`: the part of the
    /// texture panel the image may show in, whatever its zoom.
    pub(super) fn draw_uv_islands(
        &self,
        ui: &egui::Ui,
        rect: Rect,
        clip: Rect,
        mesh: &EditableMesh,
    ) {
        let painter = ui.painter_at(rect.intersect(clip));
        let components = self.mesh_components();
        let selected: std::collections::HashSet<_> = if components.mode == Mode::Face {
            components.ids.iter().copied().collect()
        } else {
            Default::default()
        };
        draw_faces(&painter, rect, mesh, &selected, crate::theme::HIGHLIGHT);
    }
    pub(crate) fn draw_paint_faces(&mut self, ui: &egui::Ui, rect: Rect, scene: &Scene) {
        if self.mesh_components().mode != Mode::Face || self.mesh_components().ids.is_empty() {
            return;
        }
        let Ok(mesh) = self.model_source() else {
            return;
        };
        let Some(id) = self.selected.as_ref() else {
            return;
        };
        let Ok(world) = scene.world_matrix(id) else {
            return;
        };
        let picker = ScenePicker::new(scene);
        let faces = self
            .mesh_components()
            .ids
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        let painter = ui.painter_at(rect);
        for triangle in visible_triangles(&mesh, &faces, world, &picker, &self.camera, rect) {
            let positions: Option<Vec<_>> = mesh
                .triangle_points(triangle)
                .into_iter()
                .map(|p| {
                    oxy_render::collider_debug::project(
                        &self.camera,
                        rect,
                        world.transform_point3(p),
                    )
                })
                .collect();
            if let Some(positions) = positions {
                painter.add(egui::Shape::convex_polygon(
                    positions,
                    crate::theme::HIGHLIGHT.gamma_multiply(0.18),
                    egui::Stroke::NONE,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Vec3};
    use oxy_core::{
        document::{Entity, Primitive, SceneKind},
        geometry::{
            edit,
            primitives::{self, Parameters},
            selection::Selection,
        },
    };
    use std::collections::HashSet;

    #[test]
    fn a_selected_folded_face_lights_up_where_it_shows() {
        let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
        let corner = cube
            .data()
            .vertices
            .iter()
            .find(|v| v.position == [0.5, 0.5, 0.5])
            .unwrap()
            .id;
        let selection = Selection {
            mode: Mode::Vertex,
            ids: vec![corner],
            through: false,
        };
        let pulled =
            edit::transform(&cube, &selection, Mat4::from_translation(Vec3::Z * 0.3)).unwrap();
        let side = |positive: bool| {
            pulled
                .data()
                .faces
                .iter()
                .find(|f| {
                    f.corners.iter().all(|c| {
                        let z = pulled.position(c.vertex).unwrap().z;
                        (z > 0.) == positive
                    })
                })
                .unwrap()
                .id
        };
        let (front, back) = (side(true), side(false));
        assert!(pulled.prepared().folded.contains(&front));

        let mut piece = Entity::new("Peça", None);
        piece.mesh = Some(pulled.clone());
        let mut scene = Scene::new("Pintura", SceneKind::ThreeD);
        scene.entities.push(piece);
        let mut camera = CameraState::for_scene(&scene);
        (camera.target, camera.yaw, camera.pitch) = (Vec3::ZERO, 0., 0.);
        let rect = Rect::from_min_size(egui::Pos2::new(40., 20.), Vec2::splat(600.));
        let picker = ScenePicker::new(&scene);
        let lit = |face: ComponentId| {
            let faces = HashSet::from([face]);
            visible_triangles(&pulled, &faces, Mat4::IDENTITY, &picker, &camera, rect).len()
        };
        assert_eq!(lit(front), 2, "both of its triangles face the camera");
        assert_eq!(lit(back), 0, "the piece covers it");
    }

    #[test]
    fn a_flat_face_costs_one_point_and_a_folded_one_a_point_per_triangle() {
        let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
        let all = |mesh: &EditableMesh| -> HashSet<ComponentId> {
            mesh.data().faces.iter().map(|f| f.id).collect()
        };
        let mut points = Vec::new();
        let shown = triangles_shown(&cube, &all(&cube), |p| {
            points.push(p);
            true
        });
        assert_eq!(shown.len(), 12, "every triangle of a face that shows");
        assert_eq!(points.len(), 6, "one point for each flat face");
        assert!(points.iter().all(|p| p.abs().max_element() == 0.5));

        let selection = Selection {
            mode: Mode::Vertex,
            ids: vec![cube.data().vertices[0].id],
            through: false,
        };
        let pulled =
            edit::transform(&cube, &selection, Mat4::from_translation(Vec3::ONE * 0.2)).unwrap();
        assert_eq!(pulled.prepared().folded.len(), 3);
        let mut count = 0;
        let hidden = triangles_shown(&pulled, &all(&pulled), |_| {
            count += 1;
            false
        });
        assert!(hidden.is_empty());
        assert_eq!(
            count,
            3 * 2 + 3,
            "two for each folded face, one for each flat one"
        );
    }
}
