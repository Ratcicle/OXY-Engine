//! A press owns one immutable selection contract. Pointer movement never edits the document.
use super::*;
use oxy_core::scene_view::SceneView;
use oxy_render::mesh_selection::{OccluderKey, Occlusion, ProjectedMesh, occluder_keys};

pub(super) const BOX_THRESHOLD: f32 = 4.;
/// What a click takes besides the component under the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Pick {
    #[default]
    Component,
    /// Alt: the loop through the edge nearest the pointer.
    Loop,
    /// Ctrl+Alt: the ring of that edge.
    Ring,
}
pub(super) struct BoxGesture {
    pub start: Pos2,
    pub initial: Components,
    pub additive: bool,
    pub through: bool,
    pub dragging: bool,
    pub hit: Option<u32>,
    /// Shift: what the gesture takes joins the selection, and nothing leaves it.
    pub extend: bool,
    pub pick: Pick,
    /// The edge a loop or a ring starts from.
    pub edge: Option<u32>,
}
impl BoxGesture {
    pub fn new(start: Pos2, initial: Components, ctrl: bool, hit: Option<u32>) -> Self {
        let through = ctrl || initial.through;
        Self {
            start,
            initial,
            additive: ctrl,
            through,
            dragging: false,
            hit,
            extend: false,
            pick: Pick::Component,
            edge: None,
        }
    }
    /// The modifiers of the press besides Ctrl. They are read once, as Ctrl is.
    pub fn with_pick(mut self, pick: Pick, extend: bool, edge: Option<u32>) -> Self {
        self.pick = pick;
        self.extend = extend;
        self.edge = edge;
        self
    }
    pub fn update(
        &mut self,
        end: Pos2,
        candidates: impl IntoIterator<Item = u32>,
        selection: &mut Components,
    ) {
        self.dragging |= self.start.distance(end) >= BOX_THRESHOLD;
        if !self.dragging {
            return;
        }
        let mut ids = if self.additive || self.extend {
            self.initial.ids.clone()
        } else {
            Vec::new()
        };
        let mut seen: std::collections::HashSet<_> = ids.iter().copied().collect();
        ids.extend(candidates.into_iter().filter(|id| seen.insert(*id)));
        selection.ids = ids;
    }
    pub fn finish(self, selection: &mut Components) {
        if self.dragging {
            return;
        }
        if self.extend && !self.additive {
            take(selection, self.hit, true);
        } else {
            selection.click(self.hit, self.additive);
        }
    }
    /// The release of a press that never became a box. `double` is the second click of a double
    /// click: it takes everything connected to the component the first one took.
    pub fn release(self, selection: &mut Components, mesh: &EditableMesh, double: bool) {
        if self.dragging {
            return;
        }
        match self.pick {
            Pick::Component if double && self.hit.is_some() => {
                let seeds: Vec<u32> = self.hit.into_iter().collect();
                let ids = oxy_core::geometry::selection::linked(mesh, selection.mode, &seeds);
                // The first click already replaced, added or toggled: the piece only joins.
                take(selection, ids, true);
            }
            Pick::Component => self.finish(selection),
            pick => {
                let ids = pick_ids(mesh, selection.mode, pick, self.hit, self.edge);
                take(selection, ids, self.extend);
            }
        }
    }
}

/// Puts `ids` in the selection, in their order: after what is there with `extend`, in its place
/// without it.
/// Whether a click that pressed at `start` on `hit` repeats the last one: the same component,
/// the pointer still on the same spot.
pub(super) fn repeats(last: Option<(Pos2, Option<u32>)>, start: Pos2, hit: Option<u32>) -> bool {
    last.is_some_and(|(at, component)| component == hit && at.distance(start) < BOX_THRESHOLD)
}
fn take(selection: &mut Components, ids: impl IntoIterator<Item = u32>, extend: bool) {
    if !extend {
        selection.ids.clear();
    }
    let mut seen: std::collections::HashSet<_> = selection.ids.iter().copied().collect();
    selection
        .ids
        .extend(ids.into_iter().filter(|id| seen.insert(*id)));
}

/// What an Alt+click takes in `mode`: the loop through `edge` or its ring. Edges in Edge mode
/// and their ends in Vertex mode. In Face mode both are the strip of faces that crosses `edge`,
/// a side of the face `hit`.
pub(super) fn pick_ids(
    mesh: &EditableMesh,
    mode: Mode,
    pick: Pick,
    hit: Option<u32>,
    edge: Option<u32>,
) -> Vec<u32> {
    use oxy_core::geometry::selection::{edge_loop, edge_ring, face_loop};
    let Some(edge) = edge else {
        return vec![];
    };
    let edges: fn(&EditableMesh, u32) -> Vec<u32> = match pick {
        Pick::Component => return vec![],
        Pick::Loop => edge_loop,
        Pick::Ring => edge_ring,
    };
    match mode {
        Mode::Object => vec![],
        Mode::Edge => edges(mesh, edge),
        Mode::Vertex => Components {
            mode: Mode::Edge,
            ids: edges(mesh, edge),
            through: false,
        }
        .vertices(mesh),
        Mode::Face => hit.map_or(vec![], |face| face_loop(mesh, face, edge)),
    }
}

/// The side of `face` closest to `pointer` on the screen: where the face loop of an Alt+click
/// leaves the face.
pub(super) fn nearest_side(projected: &ProjectedMesh, face: u32, pointer: Pos2) -> Option<u32> {
    let mesh = &projected.mesh;
    let prepared = mesh.prepared();
    let corners = &mesh.face(face)?.corners;
    (0..corners.len())
        .filter_map(|i| {
            let ends = [corners[i].vertex, corners[(i + 1) % corners.len()].vertex];
            let &edge = prepared.edge_pairs.get(&oxy_core::geometry::pair(ends))?;
            let [a, b] = projected.edges[edge]?;
            let distance = oxy_render::collider_debug::segment_distance(
                pointer,
                Pos2::new(a.x as f32, a.y as f32),
                Pos2::new(b.x as f32, b.y as f32),
            );
            Some((distance, mesh.data().edges[edge].id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, edge)| edge)
}
#[derive(Clone, PartialEq)]
struct Key {
    entity: Id,
    revision: u64,
    kind: SceneKind,
    matrix: [f32; 16],
    rect: Rect,
    scale: f32,
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Stats {
    pub projection_builds: u64,
    pub projection_hits: u64,
    pub occlusion_builds: u64,
    pub occlusion_hits: u64,
    pub hover_queries: u64,
    pub rectangle_queries: u64,
    pub through_queries: u64,
}
#[derive(Default)]
pub(super) struct ProjectionCache {
    key: Option<Key>,
    projected: Option<ProjectedMesh>,
    scene_keys: Vec<OccluderKey>,
    occlusion: Option<Occlusion>,
    hover: Option<Hover>,
    pub stats: Stats,
}
#[derive(Clone, Copy)]
struct Hover {
    position: Pos2,
    mode: Mode,
    through: bool,
    hit: Option<u32>,
    edge: Option<u32>,
}
impl ProjectionCache {
    pub fn clear(&mut self) {
        self.key = None;
        self.projected = None;
        self.scene_keys.clear();
        self.occlusion = None;
        self.hover = None;
    }
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        entity: &str,
        mesh: &EditableMesh,
        world: Mat4,
        camera: &CameraState,
        rect: Rect,
        scale: f32,
        scene: &Scene,
        view: &SceneView<'_>,
    ) {
        let physical = [
            (rect.width() * scale).max(1.) as u32,
            (rect.height() * scale).max(1.) as u32,
        ];
        let matrix = camera.matrix(physical) * world;
        let key = Key {
            entity: entity.to_owned(),
            revision: mesh.revision(),
            kind: scene.kind,
            matrix: matrix.to_cols_array(),
            rect,
            scale,
        };
        if self.key.as_ref() != Some(&key) {
            self.projected = Some(ProjectedMesh::new(mesh, matrix, rect));
            self.key = Some(key);
            self.occlusion = None;
            self.hover = None;
            self.stats.projection_builds += 1;
        } else {
            self.stats.projection_hits += 1;
        }
        let keys = occluder_keys(scene, view);
        if self.scene_keys != keys {
            self.scene_keys = keys;
            self.occlusion = None;
            self.hover = None;
        }
    }
    pub fn projected(&self) -> &ProjectedMesh {
        self.projected
            .as_ref()
            .expect("Prepared component projection")
    }
    pub fn cached_hover(
        &self,
        p: Pos2,
        mode: Mode,
        through: bool,
    ) -> Option<(Option<u32>, Option<u32>)> {
        self.hover
            .filter(|h| h.position == p && h.mode == mode && h.through == through)
            .map(|h| (h.hit, h.edge))
    }
    pub fn remember_hover(
        &mut self,
        p: Pos2,
        mode: Mode,
        through: bool,
        hit: Option<u32>,
        edge: Option<u32>,
    ) {
        self.hover = Some(Hover {
            position: p,
            mode,
            through,
            hit,
            edge,
        });
        self.stats.hover_queries += 1;
    }
    #[allow(clippy::too_many_arguments)]
    pub fn select(
        &mut self,
        mode: Mode,
        rect: Rect,
        through: bool,
        entity: &str,
        scene: &Scene,
        view: &SceneView<'_>,
        camera: &CameraState,
        viewport: Rect,
        scale: f32,
    ) -> Vec<u32> {
        self.stats.rectangle_queries += 1;
        if through {
            self.stats.through_queries += 1;
            return self.projected().select(mode, rect, None);
        }
        if self.occlusion.is_none() {
            self.occlusion = Some(Occlusion::with_target(
                scene,
                view,
                camera,
                viewport,
                scale,
                (entity, self.projected()),
            ));
            self.stats.occlusion_builds += 1;
        } else {
            self.stats.occlusion_hits += 1;
        }
        self.projected()
            .select(mode, rect, Some((self.occlusion.as_ref().unwrap(), entity)))
    }
    pub fn bytes(&self) -> usize {
        self.projected
            .as_ref()
            .map_or(0, ProjectedMesh::estimated_bytes)
            + self
                .occlusion
                .as_ref()
                .map_or(0, Occlusion::estimated_bytes)
    }
}
impl Editor {
    pub(in crate::app) fn cancel_box_selection(&mut self) -> bool {
        let Some(gesture) = self.modeling.selection_gesture.take() else {
            return false;
        };
        self.modeling.selection = gesture.initial;
        true
    }
    pub(crate) fn component_selection_stats(&self) -> (Stats, usize) {
        (
            self.modeling.projection_cache.stats,
            self.modeling.projection_cache.bytes(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn selection() -> Components {
        Components {
            mode: Mode::Face,
            ids: vec![9],
            through: false,
        }
    }
    #[test]
    fn ctrl_box_is_union_of_initial_and_current_not_accumulated_or_toggled() {
        let mut selected = selection();
        let mut gesture = BoxGesture::new(Pos2::ZERO, selected.clone(), true, Some(1));
        gesture.update(Pos2::new(20., 20.), [1, 9, 2, 1], &mut selected);
        assert_eq!(selected.ids, vec![9, 1, 2]);
        gesture.update(Pos2::new(7., 7.), [2], &mut selected);
        assert_eq!(selected.ids, vec![9, 2]);
        assert!(gesture.through);
        assert!(!selected.through);
        gesture.finish(&mut selected);
        assert_eq!(selected.ids, vec![9, 2]);
    }
    fn cancellation_after_drag(ctrl: bool) {
        let mut selected = selection();
        let mut gesture = BoxGesture::new(Pos2::ZERO, selected.clone(), ctrl, Some(1));
        gesture.update(Pos2::new(10., 10.), [3, 4], &mut selected);
        selected = gesture.initial;
        assert_eq!(selected, selection());
    }
    #[test]
    fn escape_and_focus_loss_restore_the_press_selection() {
        cancellation_after_drag(true);
        cancellation_after_drag(false);
    }
    #[test]
    fn ctrl_click_toggles_one_and_modifier_release_does_not_change_press_contract() {
        let mut selected = selection();
        BoxGesture::new(Pos2::ZERO, selected.clone(), true, Some(9)).finish(&mut selected);
        assert!(selected.ids.is_empty());
        let gesture = BoxGesture::new(Pos2::ZERO, selected.clone(), true, Some(4));
        assert!(gesture.through);
        gesture.finish(&mut selected);
        assert_eq!(selected.ids, vec![4]);
        assert!(!selected.through);
    }
    #[test]
    fn normal_drag_replaces_and_threshold_uses_logical_points() {
        let mut selected = selection();
        let mut gesture = BoxGesture::new(Pos2::ZERO, selected.clone(), false, Some(1));
        gesture.update(Pos2::new(2., 1.), [3], &mut selected);
        assert_eq!(selected.ids, vec![9]);
        gesture.update(Pos2::new(4., 0.), [3], &mut selected);
        assert_eq!(selected.ids, vec![3]);
        assert!(!gesture.through);
    }
    /// A cube: every face a quad, every edge between two of them.
    fn cube() -> EditableMesh {
        primitives::generate(Primitive::Cube, 8, Default::default()).unwrap()
    }
    fn components(mode: Mode, ids: &[u32]) -> Components {
        Components {
            mode,
            ids: ids.to_vec(),
            through: false,
        }
    }
    #[test]
    fn shift_click_adds_without_ever_taking_away_and_shift_box_keeps_what_was_selected() {
        let mut selected = selection();
        BoxGesture::new(Pos2::ZERO, selected.clone(), false, Some(4))
            .with_pick(Pick::Component, true, None)
            .finish(&mut selected);
        assert_eq!(selected.ids, vec![9, 4]);
        // On a selected component, and on nothing, the selection stays as it is.
        for hit in [Some(9), None] {
            BoxGesture::new(Pos2::ZERO, selected.clone(), false, hit)
                .with_pick(Pick::Component, true, None)
                .finish(&mut selected);
            assert_eq!(selected.ids, vec![9, 4]);
        }
        let mut gesture = BoxGesture::new(Pos2::ZERO, selected.clone(), false, None).with_pick(
            Pick::Component,
            true,
            None,
        );
        gesture.update(Pos2::new(20., 20.), [4, 2], &mut selected);
        assert_eq!(selected.ids, vec![9, 4, 2]);
        // Only Ctrl reaches what is hidden.
        assert!(!gesture.through);
    }
    /// A cube with one loop cut around it, and an edge of that cut: the corners of a plain cube
    /// are poles, where a loop of edges stops.
    fn cut_cube() -> (EditableMesh, u32) {
        let source = cube();
        let old: std::collections::HashSet<u32> =
            source.data().vertices.iter().map(|v| v.id).collect();
        let mesh = oxy_core::geometry::cuts::loop_cut(&source, source.data().edges[0].id, 1, 0.)
            .unwrap()
            .output
            .mesh;
        let edge = mesh
            .data()
            .edges
            .iter()
            .find(|e| e.vertices.iter().all(|v| !old.contains(v)))
            .unwrap()
            .id;
        (mesh, edge)
    }
    #[test]
    fn alt_click_takes_the_loop_and_ctrl_alt_the_ring_in_each_mode() {
        use oxy_core::geometry::selection::{edge_loop, edge_ring, face_loop};
        let (mesh, edge) = cut_cube();
        let (around, across) = (edge_loop(&mesh, edge), edge_ring(&mesh, edge));
        // The cut goes round the four sides; the ring crosses the six quads beside it.
        assert_eq!((around.len(), across.len()), (4, 6));
        assert_eq!(
            pick_ids(&mesh, Mode::Edge, Pick::Loop, Some(edge), Some(edge)),
            around
        );
        assert_eq!(
            pick_ids(&mesh, Mode::Edge, Pick::Ring, Some(edge), Some(edge)),
            across
        );
        // The ends of the loop's edges, each once.
        let ends = pick_ids(&mesh, Mode::Vertex, Pick::Loop, None, Some(edge));
        assert_eq!(ends, components(Mode::Edge, &around).vertices(&mesh));
        assert_eq!(ends.len(), 4);
        assert_eq!(
            pick_ids(&mesh, Mode::Vertex, Pick::Ring, None, Some(edge)).len(),
            12
        );
        let prepared = mesh.prepared();
        let (face, _) = prepared.incident_faces[prepared.edges[&edge]][0];
        let face = mesh.data().faces[face].id;
        let strip = face_loop(&mesh, face, edge);
        assert_eq!(strip.len(), 6);
        for pick in [Pick::Loop, Pick::Ring] {
            assert_eq!(
                pick_ids(&mesh, Mode::Face, pick, Some(face), Some(edge)),
                strip
            );
        }
        // Nothing to start from, nothing taken.
        assert!(pick_ids(&mesh, Mode::Edge, Pick::Loop, None, None).is_empty());
        assert!(pick_ids(&mesh, Mode::Face, Pick::Loop, None, Some(edge)).is_empty());
        assert!(pick_ids(&mesh, Mode::Edge, Pick::Component, Some(edge), Some(edge)).is_empty());
    }
    #[test]
    fn the_release_replaces_with_the_loop_and_shift_adds_it() {
        let (mesh, edge) = cut_cube();
        let around = oxy_core::geometry::selection::edge_loop(&mesh, edge);
        assert_eq!(around.len(), 4);
        let other = mesh
            .data()
            .edges
            .iter()
            .map(|e| e.id)
            .find(|id| !around.contains(id))
            .unwrap();
        let mut selected = components(Mode::Edge, &[other]);
        let press = |selected: &Components, extend| {
            BoxGesture::new(Pos2::ZERO, selected.clone(), false, Some(edge)).with_pick(
                Pick::Loop,
                extend,
                Some(edge),
            )
        };
        press(&selected, true).release(&mut selected, &mesh, false);
        assert_eq!(selected.ids[0], other);
        assert_eq!(selected.ids[1..], around);
        press(&selected, false).release(&mut selected, &mesh, false);
        assert_eq!(selected.ids, around);
        // Away from every edge an Alt+click clears, as a click on nothing does.
        BoxGesture::new(Pos2::ZERO, selected.clone(), false, None)
            .with_pick(Pick::Loop, false, None)
            .release(&mut selected, &mesh, false);
        assert!(selected.ids.is_empty());
        // A press that became a box is the box's, whatever the modifiers.
        let mut gesture = press(&selected, false);
        gesture.update(Pos2::new(20., 0.), [other], &mut selected);
        gesture.release(&mut selected, &mesh, false);
        assert_eq!(selected.ids, vec![other]);
    }
    #[test]
    fn a_double_click_is_the_same_component_on_the_same_spot() {
        let at = Pos2::new(100., 80.);
        assert!(repeats(
            Some((at, Some(7))),
            at + Vec2::new(2., 1.),
            Some(7)
        ));
        // A quick click somewhere else, on another component or after a click in a menu, is a
        // click of its own.
        assert!(!repeats(
            Some((at, Some(7))),
            at + Vec2::new(40., 0.),
            Some(7)
        ));
        assert!(!repeats(Some((at, Some(7))), at, Some(8)));
        assert!(!repeats(Some((at, Some(7))), at, None));
        assert!(!repeats(None, at, Some(7)));
    }
    #[test]
    fn a_double_click_takes_everything_connected_to_what_the_first_click_took() {
        // Two cubes in one mesh: the copy of every face is a piece of its own.
        let source = cube();
        let all = components(
            Mode::Face,
            &source.data().faces.iter().map(|f| f.id).collect::<Vec<_>>(),
        );
        let copy = oxy_core::geometry::duplicate::apply(&source, &all).unwrap();
        let mesh = copy.mesh;
        let (first, second) = (all.ids, copy.selection.ids);
        let click = |selected: &mut Components, hit: u32, ctrl: bool, shift: bool, double| {
            BoxGesture::new(Pos2::ZERO, selected.clone(), ctrl, Some(hit))
                .with_pick(Pick::Component, shift, None)
                .release(selected, &mesh, double);
        };
        let sorted = |ids: &[u32]| {
            let mut ids = ids.to_vec();
            ids.sort_unstable();
            ids
        };
        let mut selected = components(Mode::Face, &[second[3]]);
        click(&mut selected, first[2], false, false, false);
        assert_eq!(selected.ids, vec![first[2]]);
        click(&mut selected, first[2], false, false, true);
        assert_eq!(selected.ids[0], first[2]);
        assert_eq!(sorted(&selected.ids), sorted(&first));
        // With Shift the other piece joins what is selected.
        click(&mut selected, second[0], false, true, false);
        click(&mut selected, second[0], false, true, true);
        assert_eq!(selected.ids.len(), 12);
        // With Ctrl the first click toggles and the second still takes the whole piece.
        let mut selected = components(Mode::Face, &[first[0]]);
        click(&mut selected, first[0], true, false, false);
        assert!(selected.ids.is_empty());
        click(&mut selected, first[0], true, false, true);
        assert_eq!(sorted(&selected.ids), sorted(&first));
        // A double click on nothing leaves the empty selection of its first click.
        BoxGesture::new(Pos2::ZERO, selected.clone(), false, None).release(
            &mut selected,
            &mesh,
            true,
        );
        assert!(selected.ids.is_empty());
    }
    #[test]
    fn the_face_loop_leaves_by_the_side_nearest_the_pointer() {
        let mesh = cube();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(600., 400.));
        let scene = Scene::new("Teste", SceneKind::ThreeD);
        let mut camera = CameraState::for_scene(&scene);
        camera.target = Vec3::ZERO;
        camera.distance = 3.;
        let projected = ProjectedMesh::new(&mesh, camera.matrix([600, 400]), rect);
        let prepared = mesh.prepared();
        for (index, face) in mesh.data().faces.iter().enumerate() {
            let sides: Vec<usize> = (0..prepared.incident_faces.len())
                .filter(|&edge| {
                    prepared.incident_faces[edge]
                        .iter()
                        .any(|&(f, _)| f == index)
                })
                .collect();
            assert_eq!(sides.len(), 4);
            for &side in &sides {
                let [a, b] = projected.edges[side].unwrap();
                let middle = a.lerp(b, 0.5);
                let pointer = Pos2::new(middle.x as f32, middle.y as f32);
                // Seen edge-on two sides of a face share pixels: either is the nearest.
                let found = nearest_side(&projected, face.id, pointer).unwrap();
                let found = prepared.edges[&found];
                assert!(sides.contains(&found));
                let [a, b] = projected.edges[found].unwrap();
                let distance = oxy_render::collider_debug::segment_distance(
                    pointer,
                    Pos2::new(a.x as f32, a.y as f32),
                    Pos2::new(b.x as f32, b.y as f32),
                );
                assert!(distance < 1e-3, "{distance}");
            }
        }
        assert_eq!(nearest_side(&projected, u32::MAX, Pos2::ZERO), None);
    }
    #[test]
    fn projection_cache_invalidation_and_through_selection_skip_occlusion() {
        let mut scene = Scene::new("Teste", SceneKind::ThreeD);
        let mesh = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
        let mut entity = Entity::new("Peça", None);
        entity.mesh = Some(mesh.clone());
        let id = entity.id.clone();
        scene.entities.push(entity);
        let mut camera = CameraState::for_scene(&scene);
        camera.target = Vec3::ZERO;
        camera.distance = 3.;
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(600., 400.));
        let mut cache = ProjectionCache::default();
        for _ in 0..2 {
            cache.prepare(
                &id,
                &mesh,
                Mat4::IDENTITY,
                &camera,
                rect,
                1.,
                &scene,
                &SceneView::new(&scene),
            );
        }
        assert_eq!(cache.stats.projection_builds, 1);
        assert_eq!(cache.stats.projection_hits, 1);
        let through = cache.select(
            Mode::Face,
            rect,
            true,
            &id,
            &scene,
            &SceneView::new(&scene),
            &camera,
            rect,
            1.,
        );
        assert_eq!(through.len(), 6);
        assert_eq!(cache.stats.occlusion_builds, 0);
        let visible = cache.select(
            Mode::Face,
            rect,
            false,
            &id,
            &scene,
            &SceneView::new(&scene),
            &camera,
            rect,
            1.,
        );
        assert!(visible.len() < through.len());
        assert_eq!(cache.stats.occlusion_builds, 1);
        cache.select(
            Mode::Face,
            rect,
            false,
            &id,
            &scene,
            &SceneView::new(&scene),
            &camera,
            rect,
            1.,
        );
        assert_eq!(cache.stats.occlusion_builds, 1);
        assert_eq!(cache.stats.occlusion_hits, 1);
        camera.orbit([10., 0.]);
        cache.prepare(
            &id,
            &mesh,
            Mat4::IDENTITY,
            &camera,
            rect,
            1.,
            &scene,
            &SceneView::new(&scene),
        );
        assert_eq!(cache.stats.projection_builds, 2);
        cache.prepare(
            &id,
            &mesh,
            Mat4::from_translation(Vec3::X),
            &camera,
            rect,
            1.,
            &scene,
            &SceneView::new(&scene),
        );
        assert_eq!(cache.stats.projection_builds, 3);
        cache.prepare(
            &id,
            &mesh,
            Mat4::IDENTITY,
            &camera,
            rect,
            1.6,
            &scene,
            &SceneView::new(&scene),
        );
        assert_eq!(cache.stats.projection_builds, 4);
        let small = rect.shrink(40.);
        cache.prepare(
            &id,
            &mesh,
            Mat4::IDENTITY,
            &camera,
            small,
            1.6,
            &scene,
            &SceneView::new(&scene),
        );
        assert_eq!(cache.stats.projection_builds, 5);
        let replaced = mesh
            .with_shading(oxy_core::geometry::Shading::Smooth)
            .unwrap();
        cache.prepare(
            &id,
            &replaced,
            Mat4::IDENTITY,
            &camera,
            small,
            1.6,
            &scene,
            &SceneView::new(&scene),
        );
        assert_eq!(cache.stats.projection_builds, 6);
        assert!(cache.bytes() > 0);
        cache.clear();
        assert_eq!(cache.bytes(), 0);
    }
}
