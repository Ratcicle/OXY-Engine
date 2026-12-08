//! The UV tab of the Studio: the islands of the selected piece on its texture, moved, turned,
//! scaled and laid out again. The selection and what an edit moves, the edits of the buttons
//! and of the keys and the step of the undo they make are here; Desdobrar, the box and its
//! handles, the texture panel, the rows, the card, the warning of overlaps, the status line and
//! the keys are each in a module of their own.
mod card;
mod gesture;
mod overlap;
mod panel;
mod select;
mod shortcuts;
mod status;
mod toolbar;
mod unfold;

use crate::app::{Editor, Snapshot};
use egui::Color32;
use oxy_core::studio::uv::{self as apply, SMALLER};
use oxy_core::{
    document::Id,
    geometry::{
        ComponentId, EditableMesh,
        selection::Mode,
        uv::{self, Flip, UvSelection},
    },
};
pub(crate) use select::UvMode;
use select::{Combine, Picked, Selected};
pub(crate) use shortcuts::{HELP as SHORTCUTS_HELP, list as shortcuts_list};
use std::{borrow::Cow, sync::Arc};
use toolbar::Tool;
pub(crate) use toolbar::{UNFOLD_ANGLE, UNFOLD_ANGLES};
pub(crate) use unfold::STEP as UNFOLD_STEP;

/// The steps of the undo the UV tab makes.
const MOVE: &str = "Mover UV";
const SCALE: &str = "Escalar UV";
const ROTATE: &str = "Girar UV";
const MIRROR: &str = "Espelhar UV";

/// What the status line says, as the texture panel last saw the selection.
#[derive(Clone, Debug, PartialEq)]
struct Status {
    dot: Color32,
    title: String,
    hint: Cow<'static, str>,
}

/// What the UV tab keeps between frames. None of it is saved in the project.
#[derive(Default)]
pub(crate) struct UvState {
    /// What a click selects.
    mode: UvMode,
    /// Encaixar em pixels and Mover a pintura junto.
    checks: toolbar::Checks,
    /// The points selected in the mode of points. The modes of faces use the selection of the
    /// piece, which Modelagem and Pintura see too.
    points: UvSelection,
    /// The piece the points were selected on, the revision of its mesh then and what tells its
    /// topology: on another piece or topology, the points are gone.
    points_on: Option<(Id, u64, u64)>,
    /// What the button held on the image is doing.
    gesture: Option<panel::Gesture>,
    /// The islands that lie on one another, kept while the UVs and the image are the same.
    overlaps: overlap::OverlapCache,
    /// What is selected, kept while the mesh, the mode and the selection are the same.
    seen: Option<(u64, UvMode, Picked, Arc<Selected>)>,
    /// The number being typed in the card.
    draft: card::Draft,
    /// The angle being typed in Dobra até.
    angle_draft: Option<u8>,
    /// Dobra até was on the screen in the last frame, in the menu of the arrow or in Opções.
    angle_shown: bool,
    /// What the last Desdobrar was refused with, to take off the screen on the next one.
    unfold_refused: Option<String>,
    /// The button went down with a menu open: the click that closes it is not one on the piece.
    menu_pressed: bool,
    status: Option<Status>,
}
impl UvState {
    /// The tab is no longer the one on screen: the points and the gesture are of that visit.
    pub(crate) fn leave(&mut self) {
        self.points = UvSelection::default();
        self.points_on = None;
        self.draft = None;
        self.angle_draft = None;
        self.angle_shown = false;
        self.status = None;
    }
}

/// What tells the topology of `mesh` from another: its faces and the vertices of their corners,
/// whatever the UVs.
fn topology(mesh: &EditableMesh) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for face in &mesh.data().faces {
        face.id.hash(&mut hasher);
        face.corners.len().hash(&mut hasher);
        for corner in &face.corners {
            corner.vertex.hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The UV tab as the native flows read it.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QaUv {
    pub(crate) mode: UvMode,
    pub(crate) snap: bool,
    pub(crate) carry: bool,
    /// The faces lit on the image: whole islands in the mode of islands.
    pub(crate) faces: Vec<ComponentId>,
    /// How many points are selected, in the mode of points.
    pub(crate) points: usize,
    /// The bounds of the selection in pixels of the image: left, top, right, bottom.
    pub(crate) bounds: Option<[f32; 4]>,
    /// How many islands lie on another.
    pub(crate) overlapping: usize,
    /// The size of the image, in pixels.
    pub(crate) size: [u32; 2],
}

impl Editor {
    /// What the native flows read of the UV tab.
    #[cfg(test)]
    pub(crate) fn qa_uv(&mut self) -> Result<QaUv, String> {
        let mesh = self.model_source()?;
        let (_, size) = self.uv_image().ok_or("Textura ausente")?;
        let uv = &self.studio.uv;
        // Read apart from what the tab keeps: a flow that looks changes nothing.
        let selected = Selected::of(&mesh, uv.mode, &self.uv_picked());
        let scale = glam::Vec2::new(size[0] as f32, size[1] as f32);
        Ok(QaUv {
            mode: uv.mode,
            snap: uv.checks.snap,
            carry: uv.checks.carry,
            faces: selected.faces.clone(),
            points: selected.chosen.len(),
            bounds: selected.bounds.map(|bounds| {
                let (min, max) = (bounds.min * scale, bounds.max * scale);
                [min.x, min.y, max.x, max.y]
            }),
            overlapping: overlap::island_count(&uv.overlaps.groups()),
            size,
        })
    }
    /// The texture of the selected piece and its size in pixels, once its pixels are loaded.
    fn uv_image(&self) -> Option<(Id, [u32; 2])> {
        let id = self.texture_id()?;
        let image = self.state.images.get(&id)?;
        Some((id, [image.width, image.height]))
    }
    /// What is selected: the faces of the piece, when its selection is of faces, and the
    /// points of this tab.
    fn uv_picked(&self) -> Picked {
        let components = self.mesh_components();
        Picked {
            faces: if components.mode == Mode::Face {
                components.ids.clone()
            } else {
                Vec::new()
            },
            points: self.studio.uv.points.clone(),
        }
    }
    /// Selects `faces` on the piece, for Modelagem and Pintura too. The piece keeps the mode of
    /// its selection while there is nothing to change in it.
    fn uv_set_faces(&mut self, faces: Vec<ComponentId>) {
        if self.uv_picked().faces != faces {
            self.select_mesh_faces(faces);
        }
    }
    /// What is selected on `mesh`, worked out again only when the mesh, the mode or the
    /// selection changed. In the mode of islands, a selection of part of an island (as
    /// Modelagem may leave it) becomes the whole island on the piece too.
    fn uv_selected(&mut self, mesh: &EditableMesh) -> Arc<Selected> {
        let mode = self.studio.uv.mode;
        let mut picked = self.uv_picked();
        if let Some((revision, seen_mode, seen, selected)) = &self.studio.uv.seen
            && *revision == mesh.revision()
            && *seen_mode == mode
            && *seen == picked
        {
            return selected.clone();
        }
        let selected = Arc::new(Selected::of(mesh, mode, &picked));
        if mode == UvMode::Island && selected.faces != picked.faces {
            self.select_mesh_faces(selected.faces.clone());
            picked.faces.clone_from(&selected.faces);
        }
        self.studio.uv.seen = Some((mesh.revision(), mode, picked, selected.clone()));
        selected
    }
    /// What a click selects, from the row, the keys or a flow: what was selected is read in
    /// the new mode.
    pub(crate) fn set_uv_mode(&mut self, mode: UvMode) {
        let from = self.studio.uv.mode;
        if from == mode {
            return;
        }
        self.cancel_uv_gesture();
        self.studio.uv.mode = mode;
        let Ok(mesh) = self.model_source() else {
            return;
        };
        let picked = select::converted(&mesh, from, mode, &self.uv_picked());
        self.uv_set_faces(picked.faces);
        self.studio.uv.points = picked.points;
    }
    /// Why the edits of the tab wait, in a few words; nothing when they can be made.
    fn uv_locked(&mut self) -> Option<&'static str> {
        if self.selected.is_none() {
            return Some("Selecione uma peça.");
        }
        let Some(texture) = self.texture_id() else {
            return Some("Crie ou aplique uma textura primeiro.");
        };
        if self.uv_image().is_none() {
            return Some("Não foi possível ler os pixels desta textura.");
        }
        // The same rule as painting: the pixels of a texture other pieces show are not moved
        // before the person chooses between it and a copy.
        if self.studio.uv.checks.carry && self.shared_texture_waits(&texture) {
            return Some("Escolha uma opção no aviso acima.");
        }
        if self.model_source().is_err() {
            return Some("Esta peça não tem malha para mapear.");
        }
        None
    }
    /// Why the button `tool` cannot be used now, for its hover text; nothing when it can.
    fn uv_refusal(&mut self, tool: Tool) -> Option<&'static str> {
        let locked = self.uv_locked();
        self.uv_refusal_when(tool, locked)
    }
    /// [`Self::uv_refusal`], when why the edits wait is already known.
    fn uv_refusal_when(
        &mut self,
        tool: Tool,
        locked: Option<&'static str>,
    ) -> Option<&'static str> {
        if !tool.edits() {
            return None;
        }
        if locked.is_some() {
            return locked;
        }
        if self.uv_gesture_active() {
            return Some("Termine o gesto em curso.");
        }
        let mesh = self.model_source().ok()?;
        let selected = self.uv_selected(&mesh);
        let mode = self.studio.uv.mode;
        toolbar::refusal(tool, mode, selected.faces.len(), selected.chosen.len())
    }
    /// One edit of the buttons, the keys or the card, as a step of the undo named `label`:
    /// `edit` makes the piece anew from the piece, what is selected on it and the size of the
    /// image. What the core refuses is told as a notice. Answers whether the piece changed.
    fn uv_edit(
        &mut self,
        label: &str,
        edit: impl FnOnce(&EditableMesh, &Selected, [u32; 2]) -> Result<EditableMesh, String>,
    ) -> bool {
        self.uv_try_edit(label, edit).unwrap_or_else(|why| {
            self.warn(why);
            false
        })
    }
    /// [`Self::uv_edit`], with the refusal for the caller to tell.
    fn uv_try_edit(
        &mut self,
        label: &str,
        edit: impl FnOnce(&EditableMesh, &Selected, [u32; 2]) -> Result<EditableMesh, String>,
    ) -> Result<bool, String> {
        if let Some(why) = self.uv_locked() {
            return Err(why.into());
        }
        self.cancel_uv_gesture();
        let (Ok(mesh), Some((_, size))) = (self.model_source(), self.uv_image()) else {
            return Ok(false);
        };
        let selected = self.uv_selected(&mesh);
        let after = edit(&mesh, &selected, size)?;
        if uv::changed_faces(&mesh, &after).is_empty() {
            return Ok(false);
        }
        self.commit_uv(label, &mesh, after)?;
        Ok(true)
    }
    /// Puts an edit of the UVs of the selected piece into the document, as one step of the
    /// undo named `label`: the piece takes the UVs of `after`, an edit of `before`, and with
    /// Mover a pintura junto the pixels of its texture move with the faces, in the same step.
    fn commit_uv(
        &mut self,
        label: &str,
        before: &EditableMesh,
        after: EditableMesh,
    ) -> Result<(), String> {
        let piece = self.selected.clone().ok_or("Selecione uma peça.")?;
        let carry = self.texture_id().filter(|_| self.studio.uv.checks.carry);
        if let Some(texture) = &carry
            && !self.ensure_texture(texture)
        {
            return Err("Não foi possível ler os pixels desta textura.".into());
        }
        let scene = self.scene_id.clone();
        self.own_step(label, |editor| {
            let Snapshot { project, images } = &mut editor.state;
            let scene = project.scene_mut(&scene).ok_or("Cena não encontrada.")?;
            apply::apply(scene, images, &piece, before, after, carry.as_deref())
        })?;
        if let Some(texture) = carry {
            // The last stroke was painted where the faces no longer are.
            self.studio.forget_stroke();
            self.studio.stamp.forget(&texture);
            self.refresh_texture(&texture);
        }
        Ok(())
    }
    /// Girar 90°, and R.
    pub(crate) fn uv_rotate_quarter(&mut self) {
        if let Some(why) = self.uv_refusal(Tool::Rotate) {
            self.warn(why);
            return;
        }
        self.uv_edit("Girar UV 90°", |mesh, selected, size| {
            uv::rotate_quarter(mesh, &selected.moved, 1, size)
        });
    }
    /// Espelhar ↔ and ↕, and H and V.
    pub(crate) fn uv_mirror(&mut self, flip: Flip) {
        if let Some(why) = self.uv_refusal(Tool::MirrorAcross) {
            self.warn(why);
            return;
        }
        self.uv_edit(MIRROR, |mesh, selected, size| {
            uv::mirror(mesh, &selected.moved, flip, None, size)
        });
    }
    /// An arrow: the selection goes one pixel that way, and stops at the border of the image.
    pub(crate) fn uv_nudge(&mut self, by: [i8; 2]) {
        if self.uv_locked().is_some() {
            return;
        }
        self.uv_edit(MOVE, |mesh, selected, size| {
            let pixel = glam::Vec2::new(f32::from(by[0]), f32::from(by[1]))
                / glam::Vec2::new(size[0].max(1) as f32, size[1].max(1) as f32);
            let delta = uv::clamp_translation(mesh, &selected.moved, pixel);
            if delta == glam::Vec2::ZERO {
                return Ok(mesh.clone());
            }
            uv::translate(mesh, &selected.moved, delta, size)
        });
    }
    /// Ctrl+A: every island, face or point of the piece.
    pub(crate) fn uv_select_all(&mut self) {
        let Ok(mesh) = self.model_source() else {
            return;
        };
        let faces: Vec<ComponentId> = mesh.data().faces.iter().map(|face| face.id).collect();
        if self.studio.uv.mode == UvMode::Point {
            self.studio.uv.points = UvSelection::from_faces(&mesh, &faces);
        } else {
            self.uv_set_faces(faces);
        }
    }
    /// Auto UV: the selected faces go to free room of the texture, flat and at their real
    /// size. The Console says when they only fitted smaller than the rest of the piece.
    fn uv_auto(&mut self) {
        let mut smaller = false;
        let done = self.uv_edit("Auto UV", |mesh, selected, size| {
            let layout = uv::auto_layout(mesh, &selected.faces, size, None)?;
            smaller = layout.wanted.is_some_and(|wanted| layout.density < wanted);
            Ok(layout.mesh)
        });
        if done && smaller {
            self.log(SMALLER);
        }
    }
    /// Projetar da vista: the selected faces are laid out as the camera of the Studio sees
    /// them, in the place they have on the image now.
    fn uv_project(&mut self) {
        let world = self
            .selected
            .as_deref()
            .ok_or_else(|| "Selecione uma peça.".to_owned())
            .and_then(|piece| self.scene().world_matrix(piece));
        let world = match world {
            Ok(world) => world,
            Err(why) => {
                self.warn(why);
                return;
            }
        };
        let view = self.camera.view() * world;
        self.uv_edit("Projetar UV da vista", |mesh, selected, size| {
            let target = uv::projection_target(mesh, &selected.faces);
            uv::project_from_view(mesh, &selected.faces, view, target, size)
        });
    }
    /// Mostrar, in the warning of overlaps: the islands that lie on one another are selected.
    fn uv_show_overlaps(&mut self) {
        let faces = overlap::faces(&self.studio.uv.overlaps.groups());
        if faces.is_empty() {
            return;
        }
        self.cancel_uv_gesture();
        // Islands are what the warning counts: the selection shows them as such.
        self.studio.uv.mode = UvMode::Island;
        self.studio.uv.points = UvSelection::default();
        self.uv_set_faces(faces);
    }
    /// Separar, in the warning of overlaps.
    fn uv_separate(&mut self) {
        self.uv_edit("Separar ilhas", |mesh, _, size| {
            uv::separate_overlaps(mesh, size)
        });
    }
    /// A number typed in the card.
    fn uv_card_edit(&mut self, field: card::Field, value: f32) {
        let label = match field {
            card::Field::X | card::Field::Y => MOVE,
            card::Field::Width | card::Field::Height => SCALE,
            card::Field::Angle => ROTATE,
        };
        self.uv_edit(label, |mesh, selected, size| {
            let scale = glam::Vec2::new(size[0].max(1) as f32, size[1].max(1) as f32);
            let in_uv = |at: egui::Vec2| glam::Vec2::new(at.x, at.y) / scale;
            let Some(bounds) = selected.bounds else {
                return Ok(mesh.clone());
            };
            let (corner, extent) = (bounds.min * scale, bounds.size() * scale);
            let edit = card::edit_for(
                field,
                value,
                egui::vec2(corner.x, corner.y),
                egui::vec2(extent.x, extent.y),
            );
            match edit {
                None => Ok(mesh.clone()),
                Some(card::CardEdit::Move(by)) => {
                    uv::translate(mesh, &selected.moved, in_uv(by), size)
                }
                Some(card::CardEdit::Scale { factors, pivot }) => uv::scale(
                    mesh,
                    &selected.moved,
                    glam::Vec2::new(factors.x, factors.y),
                    Some(in_uv(pivot)),
                    size,
                ),
                Some(card::CardEdit::Rotate(degrees)) => {
                    uv::rotate(mesh, &selected.moved, degrees.to_radians(), None, size)
                }
            }
        });
    }
    /// Whether a button is held on the image of the UV tab.
    pub(crate) fn uv_gesture_active(&self) -> bool {
        self.studio.uv.gesture.is_some()
    }
    /// What this frame does before the tab is drawn: a gesture on another piece ends, points
    /// selected on another piece or topology go, and the overlaps are looked for again when
    /// the UVs or the image changed.
    fn uv_follow(&mut self) {
        let piece = self.selected.clone();
        if self
            .studio
            .uv
            .gesture
            .as_ref()
            .is_some_and(|gesture| Some(&gesture.piece) != piece.as_ref())
        {
            self.cancel_uv_gesture();
        }
        let mesh = self.model_source().ok();
        let (Some(piece), Some(mesh)) = (piece, mesh) else {
            let uv = &mut self.studio.uv;
            uv.points = UvSelection::default();
            uv.points_on = None;
            uv.overlaps.clear();
            return;
        };
        let uv = &mut self.studio.uv;
        let known = uv
            .points_on
            .as_ref()
            .is_some_and(|(on, revision, _)| *on == piece && *revision == mesh.revision());
        if !known {
            let shape = topology(&mesh);
            let same = uv
                .points_on
                .as_ref()
                .is_some_and(|(on, _, old)| *on == piece && *old == shape);
            if !same {
                uv.points = UvSelection::default();
            }
            uv.points_on = Some((piece.clone(), mesh.revision(), shape));
        }
        // While a gesture moves the UVs frame after frame, the warning keeps what it said.
        if uv.gesture.is_some() {
            return;
        }
        let key = self.uv_image().and_then(|(_, size)| {
            let entity = self.scene().entity(&piece)?;
            Some((overlap::OverlapKey::new(entity, size), size))
        });
        match key {
            Some((key, size)) => self
                .studio
                .uv
                .overlaps
                .refresh(key, || overlap::groups(&mesh, size)),
            None => self.studio.uv.overlaps.clear(),
        }
    }
    /// What is selected, its size on the image and the next step, for the status line.
    pub(crate) fn uv_status(&self) -> (Color32, String, Cow<'static, str>) {
        use crate::theme;
        if self.selected.is_none() {
            return (
                theme::TEXT_MUTED,
                "Nenhuma peça selecionada".into(),
                "clique numa peça para editar".into(),
            );
        }
        let Some(texture) = self.texture_id() else {
            return (
                theme::TEXT_MUTED,
                "Sem textura".into(),
                "crie uma textura para editar os UVs".into(),
            );
        };
        if self.studio.uv.checks.carry && self.shared_texture_waits(&texture) {
            return (
                theme::WARNING,
                "Edição pausada".into(),
                "escolha uma opção no aviso acima".into(),
            );
        }
        match &self.studio.uv.status {
            Some(status) => (status.dot, status.title.clone(), status.hint.clone()),
            None => (
                theme::TEXT_MUTED,
                "Sem malha para mapear".into(),
                "selecione uma peça com faces".into(),
            ),
        }
    }
    /// The UV card of the Properties, while the UV tab shows.
    pub(crate) fn uv_card(&mut self, ui: &mut egui::Ui) {
        let mode = self.studio.uv.mode;
        let locked = match self.uv_locked() {
            Some(why) => why,
            None if self.uv_gesture_active() => "Termine o gesto em curso.",
            None => "",
        };
        let mut view = card::CardView {
            summary: card::NOTHING.to_owned(),
            bounds: None,
            locked,
        };
        if let (Ok(mesh), Some((_, size))) = (self.model_source(), self.uv_image()) {
            let selected = self.uv_selected(&mesh);
            let scale = glam::Vec2::new(size[0] as f32, size[1] as f32);
            view.summary = card::summary(
                mode,
                selected.islands,
                selected.faces.len(),
                selected.chosen.len(),
            );
            view.bounds = selected.bounds.map(|bounds| {
                let (corner, extent) = (bounds.min * scale, bounds.size() * scale);
                (
                    egui::vec2(corner.x, corner.y),
                    egui::vec2(extent.x, extent.y),
                )
            });
        }
        if let Some((field, value)) = card::show(ui, &view, &mut self.studio.uv.draft) {
            self.uv_card_edit(field, value);
        }
    }
    /// A click on the piece in the 3D view: on `face`, where the image shows `at`. It selects
    /// the island of the face, the face or its points, with Shift adding and Ctrl toggling.
    pub(crate) fn uv_piece_click(
        &mut self,
        face: Option<u32>,
        at: [f32; 2],
        modifiers: egui::Modifiers,
    ) {
        let Ok(mesh) = self.model_source() else {
            return;
        };
        let mode = self.studio.uv.mode;
        let selected = self.uv_selected(&mesh);
        let Some(face) = face.or_else(|| uv::pick(&mesh, glam::Vec2::from(at), &selected.faces))
        else {
            return;
        };
        let how = Combine::of(modifiers);
        if mode == UvMode::Point {
            let target = select::points_of_faces(&mesh, &[face]);
            let current = &self.studio.uv.points.corners;
            self.studio.uv.points =
                select::corners(select::combined(current, &target.corners, how));
        } else {
            let target = select::clicked_faces(&mesh, mode, face);
            self.uv_set_faces(select::combined(&selected.faces, &target, how));
        }
    }
    /// Whether the click now on the 3D view closed a menu: its press found one open.
    pub(crate) fn uv_click_closed_menu(&self) -> bool {
        self.studio.uv.menu_pressed
    }
    /// Whether Dobra até is on the screen: the keys are for it, also out of its field, and not
    /// for the selection of the image nor for the piece.
    pub(crate) fn uv_angle_shown(&self) -> bool {
        self.uv_shown() && self.studio.uv.angle_shown
    }
    /// Whether the piece in the 3D view lights its selected faces: in the modes of faces.
    pub(crate) fn uv_lights_faces(&self) -> bool {
        self.studio.uv.mode != UvMode::Point
    }
    /// What a click selects, in the Studio's first row.
    pub(crate) fn uv_mode_choice(&mut self, ui: &mut egui::Ui) {
        let mut mode = self.studio.uv.mode;
        toolbar::mode_choice(ui, &mut mode);
        self.set_uv_mode(mode);
    }
    /// Second UV row: the edits and the two boxes at the left, the texture actions at the
    /// right.
    fn uv_toolbar(&mut self, ui: &mut egui::Ui) {
        use crate::icons::{self, Icon};
        let (rect, mut right) = crate::widgets::toolbar_right(ui, super::ROW_HEIGHT);
        icons::menu_button(
            &mut right,
            Icon::TextureNew,
            "Textura",
            "Criar, importar, exportar, mudar o tamanho, substituir ou remover o vínculo da textura.",
            true,
            |ui| self.paint_texture_actions(ui),
        );
        let mut left = crate::widgets::toolbar_left(ui, rect, &right);
        let locked = self.uv_locked();
        let refusals = toolbar::TOOLS.map(|tool| self.uv_refusal_when(tool, locked));
        let refused = |tool: Tool| {
            let place = toolbar::TOOLS.iter().position(|other| *other == tool);
            place.and_then(|place| refusals[place])
        };
        let mut checks = self.studio.uv.checks;
        let uv = &self.studio.uv;
        let mut angle =
            toolbar::Angle::new(self.unfold_angle(), uv.angle_draft).after(uv.angle_shown);
        let clicked = toolbar::row(&mut left, &mut checks, &mut angle, &refused);
        self.studio.uv.checks = checks;
        self.studio.uv.angle_draft = angle.draft;
        self.studio.uv.angle_shown = angle.shown;
        self.set_unfold_angle(angle.kept);
        match clicked {
            Some(Tool::Rotate) => self.uv_rotate_quarter(),
            Some(Tool::MirrorAcross) => self.uv_mirror(Flip::Horizontal),
            Some(Tool::MirrorDown) => self.uv_mirror(Flip::Vertical),
            Some(Tool::Auto) => self.uv_auto(),
            Some(Tool::Unfold) => self.uv_unfold(),
            Some(Tool::Project) => self.uv_project(),
            Some(Tool::Snap | Tool::Carry) | None => {}
        }
        #[cfg(test)]
        {
            self.studio.header_bottom = ui.cursor().top();
        }
    }
    pub(super) fn uv_ui(&mut self, ui: &mut egui::Ui) {
        let compact = ui.available_width() < 620. || ui.available_height() < 340.;
        if let Some(id) = self.texture_id() {
            self.ensure_texture(&id);
        }
        self.uv_follow();
        self.studio.uv.status = None;
        // Before the menus of the row are drawn: the release that closes one closes it there,
        // before the view is asked about the click.
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.studio.uv.menu_pressed = egui::Popup::is_any_open(ui.ctx());
        }
        self.uv_toolbar(ui);
        if self.selected.is_none() {
            self.viewport(ui, true);
            return;
        }
        let Some(id) = self.texture_id() else {
            let area = ui.available_rect_before_wrap();
            self.viewport(ui, true);
            self.paint_missing_texture(ui, area);
            return;
        };
        // The pixels move only with Mover a pintura junto: without it a texture other pieces
        // show is not changed, and there is nothing to choose.
        if self.studio.uv.checks.carry {
            self.shared_texture_banner(ui, &id);
        }
        let name = self
            .state
            .project
            .asset(&id)
            .map_or_else(|| "Textura".to_owned(), |asset| asset.name.clone());
        let key = self
            .state
            .images
            .buffer_identity(&id)
            .map(|identity| (id.clone(), identity));
        self.texture_and_view(ui, compact, |editor, ui| {
            editor.uv_panel(ui, &id, &name, key);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::{
        document::Primitive,
        geometry::primitives::{self, Parameters},
    };

    #[test]
    fn the_topology_is_told_apart_from_the_uvs() {
        let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
        let face = cube.data().faces[5].id;
        let selection = UvSelection::from_faces(&cube, &[face]);
        // Other UVs, the same topology: points selected on it stay selected.
        let moved = uv::rotate_quarter(&cube, &selection, 1, [96, 64]).unwrap();
        assert_ne!(cube.revision(), moved.revision());
        assert_eq!(topology(&cube), topology(&moved));
        // A face less, or another shape: the corners of before name other places.
        let mut data = cube.data().clone();
        data.faces.pop();
        let open = EditableMesh::new(data).unwrap();
        assert_ne!(topology(&cube), topology(&open));
        let ball = primitives::generate(Primitive::Sphere, 8, Parameters::default()).unwrap();
        assert_ne!(topology(&cube), topology(&ball));
    }

    #[test]
    fn the_tab_opens_on_islands_with_the_two_boxes_on() {
        let state = UvState::default();
        assert_eq!(state.mode, UvMode::Island);
        assert_eq!(
            state.checks,
            toolbar::Checks {
                snap: true,
                carry: true
            }
        );
        assert!(state.points.is_empty() && state.gesture.is_none());
        // Leaving the tab takes the points along and keeps the mode and the boxes.
        let mut state = UvState {
            mode: UvMode::Point,
            points: UvSelection {
                corners: vec![uv::UvCorner { face: 1, corner: 0 }],
            },
            points_on: Some(("peça".into(), 4, 9)),
            draft: Some((card::Field::X, 3.)),
            ..Default::default()
        };
        state.checks.snap = false;
        state.leave();
        assert!(state.points.is_empty() && state.points_on.is_none() && state.draft.is_none());
        assert_eq!(state.mode, UvMode::Point);
        assert!(!state.checks.snap);
    }
}
