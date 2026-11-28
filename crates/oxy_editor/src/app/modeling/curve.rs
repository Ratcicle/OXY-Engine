//! Desenhar curva: the editor's side of `oxy_core::geometry::curve`. Points clicked on a plane
//! facing a ready orthographic view make a smooth line, and Aplicar turns it into an ordinary
//! mesh piece inside the piece open in the Studio, as one step of the undo.
//!
//! The tool is a mesh operation for every guard (saving, the Hierarchy, the agents, the Studio
//! tabs), so the step opened when it starts stays pending until Aplicar or Esc. Only the
//! navigation is left free, to zoom and pan while tracing, and it stays out of the dialogs so
//! the ready-view keys, Enter and Backspace keep working. Ctrl+Z inside it undoes the last
//! curve step, never the whole drawing; with nothing left it cancels, as Esc does, and the
//! drawing as it was before the undoing stays for "Reabrir a última curva". A popup, a modal or
//! a focused field over the view keeps Esc and Ctrl+Z for itself.
//!
//! The result is not in the scene while drawing: [`Editor::curve_candidate`] gives the piece
//! it would be, for the view to draw.
use super::*;
mod card;
mod gesture;
mod overlay;
pub(super) mod tool;
use oxy_render::CameraView;
pub(super) use tool::{CurveTool, Memory};
use tool::{Frame, Kind, Origin, Undone};

/// The step of the undo a drawing is: begun when the tool starts, committed by Aplicar.
pub(super) const STEP: &str = "Desenhar curva";
pub(super) const NO_PIECE: &str = "Abra uma peça no Estúdio antes de desenhar uma curva.";
const POSE: &str = "Pause e grave ou descarte a pose provisória antes de desenhar uma curva.";
const PLACE: &str = "Desenhar curva funciona no Estúdio, na Modelagem de cenas 3D.";
const BUSY: &str = "Termine ou cancele a operação em curso.";
/// The Malha menu's and the + Objeto menu's tip.
pub(in crate::app) const TIP: &str = "Clique para pôr pontos numa vista pronta, por cima da \
     imagem de referência: a linha passa por eles e vira uma placa com espessura ou uma peça \
     torneada.";
pub(super) const REOPEN: &str = "Reabrir a última curva";
const REOPEN_TIP: &str = "Abre de novo a última curva aplicada ou cancelada, com os pontos e os \
     valores dela, no mesmo lugar.";
const NOTHING_TO_REOPEN: &str = "Nenhuma curva desenhada nesta sessão.";
const CHOOSE_VIEW: &str = "Escolha uma vista pronta para desenhar: Alt+1 a Alt+6.";
const UNDONE_ALL: &str = "Nada mais para desfazer: a curva foi cancelada. Malha › Reabrir a última curva traz os pontos de volta.";
const NOTHING_TO_FRAME: &str = "Ponha um ponto antes de enquadrar a curva.";

/// The tool while it is open: its state, the piece the result goes into and what Esc restores.
pub(super) struct Session {
    pub tool: CurveTool,
    /// Always the piece open in the Studio, never a selected child.
    pub parent: Id,
    /// "Destino": the new piece goes beside `parent`, under `parent`'s own parent (the root of
    /// the scene when it has none), as an object of its own; otherwise inside `parent`.
    pub loose: bool,
    /// The id the new piece gets.
    candidate: Id,
    selection: Selection,
    selected: Option<Id>,
    /// The mode and the components selected before the tool put the modelling in Object mode.
    components: Components,
    /// What the pointer holds over the view and what is under it.
    pointer: gesture::Pointer,
    /// Metade espelhada was asked for with points on the far side of the line: the card asks
    /// before it takes them away.
    ask_mirror: bool,
}

/// What the tool's start depends on, for the reason it cannot start.
#[derive(Clone, Copy, Debug)]
pub(super) struct Context {
    /// Another mesh operation is in progress.
    pub busy: bool,
    /// A handle is being dragged in the view: the gizmo, a collider or pivot handle, a body.
    /// Starting then would leave that drag held, the navigation blocked for the whole drawing
    /// and its half-done move committed as a step of its own.
    pub dragging: bool,
    /// A pose draft or the animation is playing.
    pub posing: bool,
    /// The Studio's Modelagem tab, on a 3D scene.
    pub modeling_3d: bool,
    /// A piece is open in the Studio.
    pub focus: bool,
    /// The piece open in the Studio can be drawn inside (Dentro): its world matrix has an
    /// inverse.
    pub inside: bool,
    /// The piece can go beside it (Solta): the world matrix of the open piece's parent has an
    /// inverse, or it is at the root of the scene.
    pub beside: bool,
}

/// Why the tool cannot start; nothing when it can.
pub(super) fn refusal(context: &Context) -> Option<&'static str> {
    if context.busy || context.dragging {
        Some(BUSY)
    } else if context.posing {
        Some(POSE)
    } else if !context.modeling_3d {
        Some(PLACE)
    } else if !context.focus {
        Some(NO_PIECE)
    } else if !context.inside && !context.beside {
        Some(tool::FLAT_PARENT)
    } else {
        None
    }
}

/// The Destino a drawing opens with: the one last chosen, unless only the other one works.
pub(super) fn opening_destination(remembered_loose: bool, context: &Context) -> bool {
    match (remembered_loose, context.inside, context.beside) {
        (true, true, false) => false,
        (false, false, true) => true,
        (loose, ..) => loose,
    }
}

/// Whether a world matrix can measure the new piece's position: finite, with an inverse.
fn measurable(world: Mat4) -> bool {
    world.is_finite() && world.determinant().abs() > 1e-8
}

/// The new piece's own name, by what it is.
pub(super) fn piece_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Plate => "Placa",
        Kind::Lathe => "Torneado",
    }
}

/// The object the new piece goes into: the piece open in the Studio, or with Solta its parent
/// (none at the root of the scene). `None` when the open piece is gone.
pub(super) fn destination(scene: &Scene, session: &Session) -> Option<Option<Id>> {
    let open = scene.entity(&session.parent)?;
    Some(if session.loose {
        open.parent.clone()
    } else {
        Some(open.id.clone())
    })
}

/// Where the new piece's position is measured from: the world matrix of its destination, the
/// identity at the root of the scene.
pub(super) fn destination_world(scene: &Scene, session: &Session) -> Option<Mat4> {
    match destination(scene, session)? {
        Some(parent) => scene.world_matrix(&parent).ok(),
        None => Some(Mat4::IDENTITY),
    }
}

/// A piece made inside another belongs to the same model, as Separar em nova peça does: it
/// takes its parent's `model_source`, so it is saved with the model's pieces.
pub(super) fn adopt_parent_source(scene: &mut Scene, id: &str) {
    let source = scene
        .entity(id)
        .and_then(|entity| entity.parent.as_deref())
        .and_then(|parent| scene.entity(parent))
        .and_then(|parent| parent.model_source.clone());
    if let Some(entity) = scene.entity_mut(id) {
        entity.model_source = source;
    }
}

/// Opens the step of the drawing and the tool: what the start does once the pending step is
/// committed.
pub(super) fn open(
    modeling: &mut ModelState,
    history: &mut CommandHistory,
    project: &Project,
    images: &TextureCache,
    session: Session,
) {
    history.begin(STEP, project, images);
    modeling.curve = Some(session);
}

/// Esc: the tool goes and its step with it, the project as it was. A curve with points is kept
/// for "Reabrir a última curva". Answers the session closed, whose selection the editor gives
/// back.
pub(super) fn cancel(
    modeling: &mut ModelState,
    history: &mut CommandHistory,
    project: &mut Project,
    images: &mut TextureCache,
) -> Option<Session> {
    let session = modeling.curve.take()?;
    history.cancel(project, images);
    // Also after an undo of every point: the drawing as it was before the undoing began.
    if let Some(memory) = session.tool.memory() {
        modeling.curve_memory = Some(memory);
    }
    Some(session)
}

/// Aplicar: the result becomes a piece of the session's destination, in `scene`. The tool is
/// taken out first, so the pending step can then be committed; when there is no result yet it
/// stays open and the reason comes back. Answers the new piece.
pub(super) fn apply(
    modeling: &mut ModelState,
    project: &mut Project,
    scene: &str,
) -> Result<Id, String> {
    let mut session = modeling.curve.take().ok_or("Nenhuma curva em desenho.")?;
    // The result applied is of the curve as it is now, never one waiting for a release.
    session.tool.hold_line(false);
    session.tool.hold_field(false);
    let target = project
        .scene(scene)
        .and_then(|scene| destination(scene, &session));
    let built = project.scene(scene).map(|scene| {
        let world = destination_world(scene, &session);
        session.tool.refresh(world).clone()
    });
    let piece = match built {
        Some(outcome) => match (outcome.placed, outcome.error, outcome.waiting) {
            (Some(placed), ..) => Ok(placed),
            (None, Some(reason), _) | (None, None, Some(reason)) => Err(reason),
            (None, None, None) => Err("A curva ainda não tem resultado.".to_owned()),
        },
        None => Err("Cena não encontrada.".to_owned()),
    };
    let placed = match piece {
        Ok(placed) => placed,
        Err(reason) => {
            modeling.curve = Some(session);
            return Err(reason);
        }
    };
    let Some(target) = target else {
        modeling.curve = Some(session);
        return Err("A peça aberta no Estúdio não existe mais.".to_owned());
    };
    let scene = project.scene_mut(scene).ok_or("Cena não encontrada.")?;
    let mut entity = Entity::new(piece_name(session.tool.settings().kind), None);
    entity.id = session.candidate.clone();
    entity.parent = target;
    entity.transform.position = placed.position.to_array();
    entity.mesh = Some(placed.built.mesh);
    let id = entity.id.clone();
    scene.entities.push(entity);
    adopt_parent_source(scene, &id);
    modeling.curve_memory = session.tool.memory();
    Ok(id)
}

impl ModelState {
    /// A mesh operation owns the gesture and the step of the undo: a started preview or knife
    /// path, the creation card, Encaixar vértices or Desenhar curva.
    pub(super) fn operation_active(&self) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|p| p.started || !p.path.segments.is_empty())
            || self.creation.is_some()
            || self.snap.is_some()
            || self.curve.is_some()
    }
}

impl Editor {
    pub(crate) fn curve_active(&self) -> bool {
        self.modeling.curve.is_some()
    }
    fn curve_context(&self) -> Context {
        let focus = self
            .studio
            .focus
            .as_deref()
            .filter(|id| self.scene().entity(id).is_some());
        Context {
            busy: self.mesh_operation_active(),
            dragging: self.transform_ui.gizmo_drag.is_some()
                || self.spatial_active_drag()
                || self.body_dragging(),
            posing: !self.studio.animation.drafts.is_empty() || self.studio.playing,
            modeling_3d: self.modeling_active() && self.scene().kind == SceneKind::ThreeD,
            focus: focus.is_some(),
            inside: focus
                .and_then(|id| self.scene().world_matrix(id).ok())
                .is_some_and(measurable),
            beside: focus
                .and_then(|id| self.scene().entity(id))
                .is_some_and(|open| match open.parent.as_deref() {
                    Some(parent) => self
                        .scene()
                        .world_matrix(parent)
                        .ok()
                        .is_some_and(measurable),
                    None => true,
                }),
        }
    }
    /// Why Desenhar curva cannot start now, for the menus; nothing when it can.
    pub(in crate::app) fn curve_refusal(&self) -> Option<&'static str> {
        refusal(&self.curve_context())
    }
    /// Shift+C, "+ Objeto › Desenhar curva…" and "Malha › Desenhar curva…".
    pub(crate) fn begin_curve(&mut self) {
        self.start_curve(None);
    }
    /// "Reabrir a última curva": the last curve applied or cancelled, its points, values and
    /// plane, as a new drawing inside the piece open now.
    pub(crate) fn reopen_last_curve(&mut self) {
        match self.modeling.curve_memory.clone() {
            Some(memory) => self.start_curve(Some(memory)),
            None => self.warn(NOTHING_TO_REOPEN),
        }
    }
    fn start_curve(&mut self, memory: Option<Memory>) {
        if self.mesh_operation_active() {
            return;
        }
        if let Some(reason) = self.curve_refusal() {
            self.warn(reason);
            return;
        }
        let Some(parent) = self.studio.focus.clone() else {
            return;
        };
        let loose = opening_destination(self.modeling.curve_loose, &self.curve_context());
        self.cancel_box_selection();
        let components = self.modeling.selection.clone();
        // Before the tool exists: the mode switch refuses while an operation is active.
        self.model_mode(Mode::Object);
        if self.mesh_operation_active() {
            return;
        }
        let selection = self.selection.clone();
        let selected = self.selected.clone();
        // No piece stays selected, so the inspector is the card's and nothing is picked under
        // the points; Esc gives the selection back.
        self.select(None);
        let mut tool = match &memory {
            Some(memory) => CurveTool::from_memory(memory),
            None => CurveTool::new(None),
        };
        if let Some(frame) = self.drawing_frame() {
            tool.offer_frame(frame);
        }
        self.finish_history(true);
        let session = Session {
            tool,
            parent,
            loose,
            candidate: oxy_core::document::new_id(),
            selection,
            selected,
            components,
            pointer: Default::default(),
            ask_mirror: false,
        };
        open(
            &mut self.modeling,
            &mut self.history,
            &self.state.project,
            &self.state.images,
            session,
        );
    }
    /// The drawing plane of the ready orthographic view the camera is in, if it is in one: on
    /// the view's reference picture, else through the middle of the piece open in the Studio,
    /// else through what the camera looks at.
    pub(super) fn drawing_frame(&self) -> Option<Frame> {
        let view = self.camera.current_view()?;
        if !self.camera.orthographic_3d() {
            return None;
        }
        let picture = self
            .view
            .references
            .get(view)
            .filter(|reference| reference.visible)
            .map(|reference| (reference.center(), Origin::Reference));
        let piece = || {
            self.studio_piece_bounds()
                .filter(|(min, max)| min.is_finite() && max.is_finite())
                .map(|(min, max)| ((min + max) * 0.5, Origin::Piece))
        };
        let (origin, from) = picture
            .or_else(piece)
            .unwrap_or((self.camera.target, Origin::Camera));
        Some(Frame::new(view, origin, from))
    }
    /// The camera is in the view the curve is drawn in: points can be placed.
    pub(crate) fn curve_in_view(&self) -> bool {
        self.modeling.curve.as_ref().is_some_and(|session| {
            session.tool.frame().is_some_and(|frame| {
                self.camera.current_view() == Some(frame.view) && self.camera.orthographic_3d()
            })
        })
    }
    /// Aplicar (the card, Enter): the piece is made and selected, one step of the undo.
    pub(super) fn apply_curve(&mut self) {
        if !self.curve_active() {
            return;
        }
        self.context.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        let scene = self.scene_id.clone();
        let open = self
            .modeling
            .curve
            .as_ref()
            .map(|session| (session.parent.clone(), session.loose));
        match apply(&mut self.modeling, &mut self.state.project, &scene) {
            Ok(id) => {
                self.modeling.source = None;
                // A loose piece is outside the piece open in the Studio: it opens in its place,
                // and an undo of the step goes back to that one.
                if let Some((before, true)) = open {
                    self.open_loose_piece(id.clone(), before);
                }
                self.select(Some(id));
                self.finish_history(true);
            }
            Err(reason) => self.warn(reason),
        }
    }
    /// The cancelling of Desenhar curva, for `cancel_mesh_operation`.
    pub(super) fn cancel_curve(&mut self) -> bool {
        let Some(session) = cancel(
            &mut self.modeling,
            &mut self.history,
            &mut self.state.project,
            &mut self.state.images,
        ) else {
            return false;
        };
        self.selection = session.selection;
        self.selected = session.selected;
        self.modeling.selection = session.components;
        self.modeling.source = None;
        true
    }
    /// Esc or Ctrl+Z on a point or the line being dragged: it goes back, and nothing else
    /// happens.
    pub(crate) fn cancel_curve_drag(&mut self) -> bool {
        self.modeling
            .curve
            .as_mut()
            .is_some_and(|session| gesture::cancel_press(&mut session.tool, &mut session.pointer))
    }
    /// Ctrl+Z (or Ctrl+Shift+Z and Ctrl+Y with `redo`) inside the tool. An undo with nothing
    /// left cancels the tool.
    pub(in crate::app) fn curve_undo(&mut self, redo: bool) {
        if self.cancel_curve_drag() {
            return;
        }
        let Some(session) = self.modeling.curve.as_mut() else {
            return;
        };
        if redo {
            session.tool.redo();
        } else if session.tool.undo() == Undone::Empty {
            self.cancel_mesh_operation();
            if self.modeling.curve_memory.is_some() {
                self.inform(UNDONE_ALL);
            }
        }
    }
    /// Esc and the undo keys while drawing, read before anything else takes them. While a
    /// field of the card has the focus, or a modal, a popup, the help or a dialog is over the
    /// view, they are that one's: Esc closes it and the drawing stays. Answers whether one was
    /// taken.
    pub(in crate::app) fn curve_keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.curve_active()
            || keys_taken(ctx)
            || self.modeling.help
            || self.pending.is_some()
            || self.pending_preferences.is_some()
        {
            return false;
        }
        match ctx.input_mut(drawing_key) {
            Some(DrawingKey::Escape) => {
                if !self.cancel_curve_drag() {
                    self.cancel_mesh_operation();
                }
            }
            Some(DrawingKey::Redo) => self.curve_undo(true),
            Some(DrawingKey::Undo) => self.curve_undo(false),
            None => return false,
        }
        true
    }
    /// The keys of the tool inside `mesh_shortcuts`: Enter applies, Backspace and Delete take a
    /// point away, V turns the chosen point between Suave and Canto. Every other key of the
    /// modelling stays out while drawing, and these too while the pointer holds a point or
    /// the line, whose drag is one step of its own.
    pub(super) fn curve_shortcuts(&mut self, ctx: &egui::Context) -> bool {
        let Some(session) = self.modeling.curve.as_mut() else {
            return false;
        };
        // A menu or a popover open over the view keeps its keys too.
        let held = session.pointer.press.is_some()
            || session.tool.drag.is_some()
            || egui::Popup::is_any_open(ctx);
        match ctx.input(|i| drawing_shortcut(i, held)) {
            Some(DrawingShortcut::Apply) => self.apply_curve(),
            Some(DrawingShortcut::Remove) => {
                session.tool.remove_selected_or_last();
            }
            Some(DrawingShortcut::Corner) => {
                if !session.tool.toggle_selected_corner() {
                    self.inform(gesture::NO_CORNER_POINT);
                }
            }
            None => {}
        }
        true
    }
    /// "Enquadrar curva": the camera takes in the points and the line drawn, in the view it is
    /// in.
    pub(super) fn frame_curve(&mut self) {
        let Some(tool) = self.modeling.curve.as_ref().map(|s| &s.tool) else {
            return;
        };
        let Some(frame) = tool.frame() else {
            return;
        };
        // In plane coordinates: the clicked points and the sampled line.
        let mut plane: Vec<glam::Vec2> = tool.drawing.points.iter().map(|p| p.at).collect();
        if let Some(outcome) = tool.outcome() {
            let origin = tool.line_origin();
            plane.extend(outcome.outline.iter().map(|c| *c + origin));
        }
        let Some(first) = plane.first().copied() else {
            self.inform(NOTHING_TO_FRAME);
            return;
        };
        let (min, max) = plane
            .iter()
            .fold((first, first), |(min, max), p| (min.min(*p), max.max(*p)));
        // The box as the view sees it: its width along the screen's x, its height along y,
        // whichever world axes the view looks along.
        let center = frame.world_point((min + max) * 0.5);
        let half = ((max - min) * 0.5).extend(0.);
        let size = self.editor_size;
        super::super::viewport::frame_box(&mut self.camera, center - half, center + half, size);
    }
    /// Once a frame while drawing: the tool goes if its piece is no longer open, the plane
    /// follows the ready view until the first point, and the result is built when the curve
    /// or the parent changed.
    pub(in crate::app) fn curve_step(&mut self) {
        let Some(parent) = self.modeling.curve.as_ref().map(|s| s.parent.clone()) else {
            return;
        };
        let open = self.modeling_active()
            && self.studio.focus.as_deref() == Some(parent.as_str())
            && self.scene().entity(&parent).is_some();
        if !open {
            self.cancel_mesh_operation();
            return;
        }
        let frame = self
            .modeling
            .curve
            .as_ref()
            .is_some_and(|s| s.tool.drawing.points.is_empty())
            .then(|| self.drawing_frame())
            .flatten();
        if let (Some(session), Some(frame)) = (self.modeling.curve.as_mut(), frame) {
            session.tool.offer_frame(frame);
        }
        self.refresh_curve();
    }
    /// Builds the result of the curve as it is now, if it changed since the last time, under
    /// its destination where it is now. Answers whether there is a result to apply.
    pub(in crate::app) fn refresh_curve(&mut self) -> bool {
        let Some(session) = self.modeling.curve.as_ref() else {
            return false;
        };
        let world = destination_world(self.scene(), session);
        self.modeling
            .curve
            .as_mut()
            .is_some_and(|session| session.tool.refresh(world).placed.is_some())
    }
    /// The status line while drawing.
    pub(super) fn curve_status(
        &self,
    ) -> Option<(egui::Color32, String, std::borrow::Cow<'static, str>)> {
        use crate::theme;
        let session = self.modeling.curve.as_ref()?;
        let tool = &session.tool;
        let Some(frame) = tool.frame() else {
            return Some((
                theme::WARNING,
                "Desenhar curva".into(),
                "escolha uma vista pronta para desenhar: Alt+1 a Alt+6 · Esc cancela".into(),
            ));
        };
        let view = super::super::viewport_controls::view_name(frame.view);
        if !self.curve_in_view() {
            return Some((
                theme::WARNING,
                "Curva fora da vista".into(),
                back_to_view(frame.view).into(),
            ));
        }
        let outcome = tool.outcome();
        let kind = match tool.settings().kind {
            Kind::Plate => "Placa",
            Kind::Lathe => "Torno",
        };
        // A result ready to apply names the status, in green; while drawing, the dot is the
        // curve's yellow. What the pointer is over changes only the hint.
        let ready = outcome
            .filter(|o| o.error.is_none())
            .and_then(|o| o.placed.as_ref())
            .map(|placed| {
                let faces = placed.built.mesh.data().faces.len();
                if tool.drawing.closed {
                    format!("Curva fechada · {kind} · {faces} faces")
                } else {
                    format!("Curva · {kind} · {faces} faces")
                }
            });
        let drawing = format!("Desenhando curva · {view}");
        let (over_dot, over_title) = match &ready {
            Some(title) => (theme::SUCCESS, title.clone()),
            None => (theme::CURVE, drawing.clone()),
        };
        // What the pointer holds or is over comes first: it is what the next click does.
        let line_name = if tool.settings().kind == Kind::Lathe {
            "o eixo"
        } else {
            "a linha do meio"
        };
        match (session.pointer.press, session.pointer.hover) {
            (Some(gesture::Press::Dragging), _) => {
                return Some((
                    theme::CURVE,
                    format!("Movendo ponto · {view}"),
                    "solte para deixar · Alt sem encaixe · Esc põe de volta".into(),
                ));
            }
            (Some(gesture::Press::Line(_)), _) => {
                return Some((
                    theme::CURVE,
                    format!("Movendo {line_name} · {view}"),
                    "solte para deixar · Alt sem encaixe · Esc põe de volta".into(),
                ));
            }
            (None, Some(gesture::Target::Point(0))) if gesture::can_close(tool) => {
                return Some((
                    theme::CURVE,
                    drawing,
                    "clique para fechar o contorno · Esc cancela".into(),
                ));
            }
            (None, Some(gesture::Target::Insert { .. })) => {
                return Some((
                    over_dot,
                    over_title,
                    "Shift+clique põe um ponto aqui na linha · Esc cancela".into(),
                ));
            }
            (None, Some(gesture::Target::Tab)) => {
                return Some((
                    over_dot,
                    over_title,
                    format!("arraste para mover {line_name} · Alt sem encaixe").into(),
                ));
            }
            _ => {}
        }
        if let Some(error) = outcome.and_then(|o| o.error.clone()) {
            return Some((theme::WARNING, format!("Curva · {kind}"), error.into()));
        }
        if let Some(title) = ready {
            let hint = if tool.finished() {
                "arraste os pontos para ajustar · Enter aplica · Esc cancela"
            } else {
                "clique põe mais pontos · duplo clique no último termina · Enter aplica · Esc cancela"
            };
            return Some((theme::SUCCESS, title, hint.into()));
        }
        let next = if tool.mirrored() {
            "termine na linha do meio"
        } else if tool.settings().kind == Kind::Plate {
            "clique no primeiro ponto para fechar"
        } else {
            "duplo clique no último termina"
        };
        Some((
            theme::CURVE,
            drawing,
            format!(
                "clique para pôr pontos · {next} · V troca suave e canto · Ctrl+Z desfaz o último · Esc cancela"
            )
            .into(),
        ))
    }
    /// Where the view hands the pointer to the tool, before the Bisturi and every other tool:
    /// the press is the curve's, so no piece is picked and no box starts under the points.
    /// Answers true while the tool is open.
    pub(super) fn curve_viewport(
        &mut self,
        ui: &mut egui::Ui,
        _scene: &Scene,
        rect: Rect,
        _response: &egui::Response,
    ) -> bool {
        if !self.curve_active() {
            return false;
        }
        // What the card or the keys changed since the frame began.
        self.refresh_curve();
        // The scene of this frame was rendered before the pointer below moved anything: when
        // the curve or its result changes now, the next frame draws it, also with the pointer
        // still.
        let drawn = self.curve_drawn();
        let answer = self.curve_pointer(ui, rect);
        if self.curve_drawn() != drawn {
            ui.ctx().request_repaint();
        }
        answer
    }
    /// What the view drew of the curve: the revision of the curve and of its result's mesh.
    fn curve_drawn(&self) -> Option<(u64, Option<u64>)> {
        let tool = &self.modeling.curve.as_ref()?.tool;
        let mesh = tool
            .outcome()
            .and_then(|o| o.placed.as_ref())
            .map(|p| p.built.mesh.revision());
        Some((tool.revision(), mesh))
    }
    /// The pointer over the view while drawing, and the overlay.
    fn curve_pointer(&mut self, ui: &mut egui::Ui, rect: Rect) -> bool {
        let in_view = self.curve_in_view();
        let free = |p: Pos2| {
            self.viewport_free_at(rect, p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
        };
        let navigating = self.navigation.active
            || ui.input(|i| {
                i.pointer.button_down(egui::PointerButton::Middle)
                    || i.pointer.button_down(egui::PointerButton::Secondary)
            });
        let pressed = ui
            .input(|i| {
                i.pointer
                    .primary_pressed()
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            })
            .filter(|p| !navigating && free(*p));
        let hover = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| !navigating && free(*p));
        if !in_view {
            // The plane stays where it was taken: out of its view the clicks only say how to
            // go back.
            if let Some(session) = self.modeling.curve.as_mut() {
                gesture::cancel_press(&mut session.tool, &mut session.pointer);
                session.pointer.press = None;
                session.pointer.hover = None;
            }
            if pressed.is_some() {
                let frame = self.modeling.curve.as_ref().and_then(|s| s.tool.frame());
                match frame {
                    Some(frame) => self.inform(back_to_view(frame.view)),
                    None => self.inform(CHOOSE_VIEW),
                }
            }
            self.refresh_curve();
            let shown = self.curve_shown(rect);
            self.draw_curve(ui, rect, &shown);
            return true;
        }
        let shown = self.curve_shown(rect);
        let (down, latest, alt, shift, double) = ui.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.latest_pos(),
                i.modifiers.alt,
                i.modifiers.shift,
                i.pointer
                    .button_double_clicked(egui::PointerButton::Primary)
                    || i.pointer
                        .button_triple_clicked(egui::PointerButton::Primary),
            )
        });
        let grid = self.view.grid_size;
        let camera = &self.camera;
        let Some(session) = self.modeling.curve.as_mut() else {
            return true;
        };
        let Some(frame) = session.tool.frame() else {
            return true;
        };
        let plane = |p: Pos2| {
            super::viewport::plane(camera, rect, p, frame.origin, frame.normal)
                .map(|world| frame.plane_point(world))
        };
        let input = gesture::Input {
            pressed,
            down,
            latest,
            hover,
            alt,
            shift,
            double,
            grid,
            plane: &plane,
        };
        let said = gesture::step(&mut session.tool, &mut session.pointer, &shown, &input);
        let cursor = match (session.pointer.press, session.pointer.hover) {
            (Some(gesture::Press::Dragging), _) => Some(egui::CursorIcon::Grabbing),
            (Some(gesture::Press::Line(_)), _) | (None, Some(gesture::Target::Tab)) => {
                Some(match session.tool.settings().line {
                    oxy_core::geometry::curve::Line::Vertical => egui::CursorIcon::ResizeColumn,
                    oxy_core::geometry::curve::Line::Horizontal => egui::CursorIcon::ResizeRow,
                })
            }
            (None, Some(gesture::Target::Point(0))) if gesture::can_close(&session.tool) => {
                Some(egui::CursorIcon::PointingHand)
            }
            (None, Some(gesture::Target::Point(_))) => Some(egui::CursorIcon::Grab),
            (None, Some(_)) => Some(egui::CursorIcon::Crosshair),
            _ => None,
        };
        if let Some(cursor) = cursor {
            ui.ctx().set_cursor_icon(cursor);
        }
        match said {
            Some(gesture::Said::Warn(refusal)) => self.warn(refusal),
            Some(gesture::Said::Inform(text)) => self.inform(text),
            None => {}
        }
        self.refresh_curve();
        let shown = self.curve_shown(rect);
        self.draw_curve(ui, rect, &shown);
        true
    }
    /// The piece the curve would make now, for the view to draw while the card is open; none
    /// while there is no result.
    pub(crate) fn curve_candidate(&self) -> Option<Entity> {
        let session = self.modeling.curve.as_ref()?;
        let placed = session.tool.outcome()?.placed.as_ref()?;
        let mut entity = Entity::new(piece_name(session.tool.settings().kind), None);
        entity.id = session.candidate.clone();
        entity.parent = destination(self.scene(), session)?;
        entity.transform.position = placed.position.to_array();
        entity.mesh = Some(placed.built.mesh.clone());
        Some(entity)
    }
    /// The two entries of the Malha menu, in its section Peça.
    pub(super) fn curve_menu_items(&mut self, ui: &mut egui::Ui) {
        let reason = self.curve_refusal();
        let response = ui
            .add_enabled(
                reason.is_none(),
                egui::Button::new("Desenhar curva…").shortcut_text("Shift+C"),
            )
            .on_hover_text(TIP)
            .on_disabled_hover_text(reason.unwrap_or_default());
        if response.clicked() {
            self.begin_curve();
            ui.close();
        }
        let reason = if self.modeling.curve_memory.is_none() {
            Some(NOTHING_TO_REOPEN)
        } else {
            reason
        };
        let response = ui
            .add_enabled(reason.is_none(), egui::Button::new(REOPEN))
            .on_hover_text(REOPEN_TIP)
            .on_disabled_hover_text(reason.unwrap_or_default());
        if response.clicked() {
            self.reopen_last_curve();
            ui.close();
        }
    }
}

/// Something over the view owns Esc and the undo keys this frame: a text field with the focus,
/// a modal (the help of the modelling, the unsaved-changes dialog) or an open popup (a menu, the
/// Visualização popover with the picture's opacity). The drawing leaves the keys to it.
pub(super) fn keys_taken(ctx: &egui::Context) -> bool {
    crate::graph_ui::text_input_active(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
        || egui::Popup::is_any_open(ctx)
}

/// Esc and the undo keys of the drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DrawingKey {
    Escape,
    Undo,
    Redo,
}
/// Which of Esc, Ctrl+Z and Ctrl+Shift+Z (or Ctrl+Y) was pressed; the undo keys are taken.
pub(super) fn drawing_key(i: &mut egui::InputState) -> Option<DrawingKey> {
    if i.key_pressed(egui::Key::Escape) {
        return Some(DrawingKey::Escape);
    }
    let redo = i.consume_key(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    ) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
    if redo {
        Some(DrawingKey::Redo)
    } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z) {
        Some(DrawingKey::Undo)
    } else {
        None
    }
}

/// The other keys of the drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DrawingShortcut {
    /// Enter.
    Apply,
    /// Backspace or Delete: a point, never a piece.
    Remove,
    /// V.
    Corner,
}
/// What a key does while drawing; nothing while the pointer holds a point or the line
/// (`held`), so a drag stays one step that Esc puts back whole.
pub(super) fn drawing_shortcut(i: &egui::InputState, held: bool) -> Option<DrawingShortcut> {
    if held {
        None
    } else if i.key_pressed(egui::Key::Enter) {
        Some(DrawingShortcut::Apply)
    } else if i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete) {
        Some(DrawingShortcut::Remove)
    } else if i.modifiers.is_none() && crate::widgets::pressed_once(i, egui::Key::V) {
        Some(DrawingShortcut::Corner)
    } else {
        None
    }
}

/// Whether a mesh operation keeps the camera still: every one but Desenhar curva, which leaves
/// the wheel, the pan and the fly free to trace a picture.
pub(in crate::app) fn operation_blocks_navigation(modeling: &ModelState) -> bool {
    modeling.operation_active() && modeling.curve.is_none()
}

/// "Volte à vista Frente (Alt+1) para continuar a curva."
fn back_to_view(view: CameraView) -> String {
    format!(
        "Volte à vista {} ({}) para continuar a curva.",
        super::super::viewport_controls::view_name(view),
        super::super::viewport_controls::view_shortcut(view)
    )
}

/// What the native QA reads of a curve being drawn.
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct QaCurve {
    /// The clicked points in plane coordinates, and whether each is a Canto.
    pub points: Vec<(glam::Vec2, bool)>,
    pub selected: Option<usize>,
    pub closed: bool,
    pub ended: bool,
    pub lathe: bool,
    pub mirror: bool,
    pub axis_offset: f32,
    pub fill_rings: bool,
    /// The drawing plane: its origin, right and up, and where the origin came from.
    pub frame: Option<(Vec3, Vec3, Vec3, &'static str)>,
    pub in_view: bool,
    /// The sampled line in plane coordinates (not relative to the line).
    pub outline: Vec<glam::Vec2>,
    pub crossings: usize,
    pub across: usize,
    /// The samples painted red past the axis, in plane coordinates.
    pub across_at: Vec<glam::Vec2>,
    pub error: Option<String>,
    pub waiting: Option<String>,
    /// The result's mesh, while there is one.
    pub result: Option<EditableMesh>,
    pub halves: [bool; 2],
    /// The tab of the line in `rect`.
    pub tab: Option<Rect>,
    pub parent: Id,
    pub loose: bool,
}
#[cfg(test)]
impl Editor {
    /// The curve being drawn, as the view `rect` shows it.
    pub(crate) fn qa_curve(&self, rect: Rect) -> Option<QaCurve> {
        let session = self.modeling.curve.as_ref()?;
        let tool = &session.tool;
        let outcome = tool.outcome();
        let origin = tool.line_origin();
        let tab = self.curve_shown(rect).tab;
        Some(QaCurve {
            points: tool
                .drawing
                .points
                .iter()
                .map(|p| (p.at, p.corner))
                .collect(),
            selected: tool.drawing.selected,
            closed: tool.drawing.closed,
            ended: tool.drawing.ended,
            lathe: tool.settings().kind == Kind::Lathe,
            mirror: tool.settings().mirror,
            axis_offset: tool.settings().axis_offset,
            fill_rings: tool.settings().fill_rings,
            frame: tool.frame().map(|f| {
                let from = match f.from {
                    Origin::Reference => "imagem",
                    Origin::Piece => "peça",
                    Origin::Camera => "câmera",
                };
                (f.origin, f.right, f.up, from)
            }),
            in_view: self.curve_in_view(),
            outline: outcome.map_or_else(Vec::new, |o| {
                o.outline.iter().map(|c| *c + origin).collect()
            }),
            crossings: outcome.map_or(0, |o| o.crossings.len()),
            across: outcome.map_or(0, |o| o.across.len()),
            across_at: outcome.map_or_else(Vec::new, |o| {
                o.across
                    .iter()
                    .filter_map(|&i| o.outline.get(i).map(|c| *c + origin))
                    .collect()
            }),
            error: outcome.and_then(|o| o.error.clone()),
            waiting: outcome.and_then(|o| o.waiting.clone()),
            result: outcome
                .and_then(|o| o.placed.as_ref())
                .map(|p| p.built.mesh.clone()),
            halves: outcome.map_or([false; 2], |o| o.halves),
            tab,
            parent: session.parent.clone(),
            loose: session.loose,
        })
    }
    /// The undo's length, whether a step is pending and the label of the last one.
    pub(crate) fn qa_history(&self) -> (usize, bool, Option<String>) {
        (
            self.history.undo_len(),
            self.history.is_pending(),
            self.history.undo_label().map(str::to_owned),
        )
    }
    /// Whether "Reabrir a última curva" has a curve to bring back.
    pub(crate) fn qa_curve_memory(&self) -> Option<usize> {
        self.modeling
            .curve_memory
            .as_ref()
            .map(|m| m.drawing.points.len())
    }
}

#[cfg(test)]
mod tests;
