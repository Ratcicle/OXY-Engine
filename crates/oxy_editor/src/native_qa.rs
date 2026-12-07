//! Opt-in native integration test. Inputs enter only this eframe application's RawInput.
//! It never sends OS keyboard/mouse input and does not require foreground ownership.
use crate::app::{Editor, Snapshot};
mod agents;
mod body_offset;
mod camera_authoring;
mod cameras;
mod cuts;
mod direct;
mod estudio;
mod export;
mod final_flow;
mod focus;
mod guide_scripts;
mod input_guide;
mod inspector;
mod layout;
mod library;
mod library_dialogs;
mod mesh;
mod modeling;
mod movement;
mod movement_lab;
mod painting;
mod pause;
mod physics;
mod portable;
mod recipes;
mod scripts;
mod spatial;
mod suite;
mod ux;
mod variables;
use egui::{Color32, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use oxy_core::document::{Id, SceneKind, new_id};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// The letter of a clipboard shortcut: C, X or V.
#[derive(Clone, Copy)]
enum ClipKey {
    Copy,
    Cut,
    Paste,
}

#[derive(Clone)]
enum Action {
    BodyPatch(&'static str),
    BodyField(&'static str),
    BodyDrag(usize, f32, bool),
    CameraDrag(oxy_core::camera_authoring::CameraField, f32, bool),
    MeasureCamera(&'static str),
    Direct(&'static str),
    DirectDrag {
        pixels: f32,
        cancel: bool,
    },
    Final(&'static str),
    Click(&'static str),
    SelectEntity(&'static str),
    ControlSelect(&'static str),
    DoubleEntity(&'static str),
    Context(&'static str),
    ContextEntity(&'static str),
    Reparent(&'static str, &'static str),
    EditValue(&'static str, &'static str),
    Scroll(&'static str, f32),
    ScrollAt(&'static str, f32),
    DeleteTextureAsset,
    OptionalClick(&'static str),
    /// The text nearest the left edge: a menu over the viewport, against the same words in the
    /// side panel, which may stand higher.
    ClickLeftmost(&'static str),
    Text(&'static str),
    Key(Key, bool),
    Chord(Key, Modifiers),
    ComponentClick([f32; 3], bool),
    /// A click on the selected piece at this local point with these modifiers held; a double
    /// click with `true`.
    ComponentGesture([f32; 3], Modifiers, bool),
    /// The control registered for QA under this label, whatever text is painted with the same
    /// words elsewhere.
    ClickControl(&'static str),
    /// The control registered for QA under this label, clicked this far across its width (0
    /// is its left, 1 its right), at its middle height: a slider set by a click.
    ClickAt(&'static str, f32),
    /// The control registered for QA under this label, clicked this many times with these
    /// keys held: a Ctrl+click, or a double click.
    ClickControlWith(&'static str, Modifiers, usize),
    WorldClick([f32; 3]),
    ComponentBox,
    Hold(Key, usize),
    HoldSeconds(Key, f32),
    RelativeLook(Vec2),
    Wait(usize),
    /// Waits wall-clock time without input: egui's tooltips and the scripts' watcher count
    /// seconds, not frames.
    WaitSeconds(f32),
    /// Leaves the open bottom dock this tall, as the person dragging its edge would; the tab
    /// it shows keeps it within its heights.
    DockHeight(f32),
    Card,
    Resize(Vec2),
    ResizePhysical(Vec2),
    Screenshot(&'static str),
    Check(&'static str),
    DragNode(&'static str),
    SelectNode(&'static str),
    ConnectPorts,
    Paint,
    PaintFace {
        new: bool,
        image: bool,
    },
    /// A click on the texture of the Pintura tab at this point of the image, as fractions of
    /// its sides, with these modifiers held. For the image fitted to its panel.
    ImageClick([f32; 2], Modifiers),
    /// A click on the texture panel of the Pintura tab at this point of the area the image is
    /// drawn in, as fractions of its sides, whatever the zoom.
    CanvasClick([f32; 2]),
    /// A drag on the texture of the Pintura and UV tabs between two points of the image, as
    /// fractions of its sides. For the image fitted to its panel.
    ImageDrag([f32; 2], [f32; 2]),
    /// ImageDrag that keeps holding the button, and these modifiers with it, until `Release`.
    ImageHold([f32; 2], [f32; 2], Modifiers),
    /// A click in the middle of the selected piece in the 3D view, with these modifiers held.
    PieceClick(Modifiers),
    /// A drag from the middle of the selected piece, this many points of the screen, that keeps
    /// holding the button until `Release`.
    PieceHold([f32; 2]),
    /// A drag that starts on the control registered for QA under this label and goes this much
    /// of the sides of the texture's image: a handle of the UV box pulled by so many pixels.
    ControlDrag(&'static str, [f32; 2]),
    /// The round handle of the UV box dragged around the middle of the box by this many
    /// degrees, clockwise.
    UvTurn(f32),
    GizmoX,
    GizmoUniform,
    GizmoZ,
    GizmoDelta(f32),
    /// Drags the X handle and keeps holding it; `Release` lets go.
    GizmoHold(f32),
    GizmoCancel(f32),
    SpatialDrag {
        face: Option<usize>,
        delta: [f32; 3],
        cancel: bool,
    },
    Spatial3D,
    InterfaceScale(f32),
    PanZoom,
    WheelZoom(f32),
    CollapseEntity(&'static str),
    /// Presses on the control registered for QA as the first label and moves to the second,
    /// holding the button: the next actions see the drag over its target.
    DragHold(&'static str, &'static str),
    /// Releases the button held by DragHold or ImageHold where the pointer is.
    Release,
    /// DragHold from the control registered for QA as the label to where this point of the
    /// world shows in the scene view.
    DragHoldWorld(&'static str, [f32; 3]),
    /// A file from another program, by its path from the project's folder, hovers the window
    /// with the pointer over the control registered for QA, or the text, of the second label.
    HoverFile(&'static str, &'static str),
    /// HoverFile over where this point of the world shows in the scene view.
    HoverFileWorld(&'static str, [f32; 3]),
    /// The file hovering is dropped where the pointer is.
    DropFile,
    /// Ctrl+C, Ctrl+X or Ctrl+V, with Shift held for the pose: the events egui-winit makes of
    /// those keys, which never arrive as key presses.
    Clipboard {
        clip: ClipKey,
        shift: bool,
    },
    /// A drag on the timeline from the lane registered for QA as the first label, at this
    /// fraction of its width, to the second lane at its fraction.
    LaneDrag(&'static str, f32, &'static str, f32),
    /// A drag from the control registered as the first label to this fraction of the width of
    /// the lane registered as the second, at the control's own height.
    DragToLane(&'static str, &'static str, f32),
    /// Two clicks on the control registered as the label, then this text over its value and
    /// Enter.
    TypeInto(&'static str, &'static str),
    /// The wheel over the control registered as the label, by this much, with these keys held.
    WheelOver(&'static str, f32, Modifiers),
    /// The wheel by this many notches where the pointer is, without moving it: over a drag
    /// that GizmoHold keeps holding.
    WheelHold(f32),
    /// The X handle of the gizmo dragged as far as the selected piece's local point `local`
    /// would go to `local + by` on the screen; still held with `hold`, until `Release`.
    GizmoBy {
        local: [f32; 3],
        by: [f32; 3],
        hold: bool,
    },
    /// A click on the plane of the curve being drawn, at this point in plane coordinates,
    /// with these keys held; a double click with `true`.
    PlaneClick([f32; 2], Modifiers, bool),
    /// A drag on the plane of the curve, between two points in plane coordinates.
    PlaneDrag([f32; 2], [f32; 2]),
    /// A click on the middle of this segment of the curve's sampled line, with these keys held.
    LineClick(usize, Modifiers),
    /// The tab of the curve's middle line or axis dragged this many metres along the plane's
    /// right.
    TabDrag(f32),
    ReopenProject,
    Idle,
}

#[derive(Default)]
struct Report {
    done: bool,
    error: Option<String>,
    steps: Vec<String>,
    screenshots: Vec<String>,
}
struct TextTarget {
    text: String,
    rect: Rect,
    /// Painted below the open modal's layer: egui sends it no clicks.
    behind_modal: bool,
    /// Cut short with an ellipsis where its room ended.
    elided: bool,
}
#[derive(Default)]
struct Surface {
    direct_handle: Option<Pos2>,
    texts: Vec<TextTarget>,
    canvas: Option<Rect>,
    png: Option<Rect>,
    native_viewport: Option<Rect>,
    pixels_per_point: f32,
    ports: Vec<Pos2>,
    /// Content of the open modal dialog: egui sends clicks only there and to its popups.
    modal: Option<Rect>,
    gizmo_x: Option<Pos2>,
    gizmo_uniform: Option<Pos2>,
    gizmo_z: Option<Pos2>,
    /// The open bottom dock as egui keeps it (the collapsed dock is a panel of its own).
    dock: Option<Rect>,
    /// Dashes painted in the colour of a fold line.
    fold_dashes: usize,
    /// The whole window, in points.
    screen: Option<Rect>,
}

/// The middle of the text `label` names on `surface` (only on the logic canvas with
/// `only_canvas`; `logic` when the Lógica tab shows). An open modal receives the clicks, so its
/// controls win over the same text behind it, whatever its geometry. Logic nodes repeat
/// parameter values that the inspector edits: a control outside the graph wins over the same
/// text drawn on the canvas. Then the highest one wins.
fn pick_text(surface: &Surface, label: &str, only_canvas: bool, logic: bool) -> Option<Pos2> {
    let in_canvas = |target: &TextTarget| {
        surface
            .canvas
            .is_some_and(|canvas| canvas.contains(target.rect.center()))
    };
    // The modal's own controls are never the graph's, even drawn over it.
    let on_canvas = |target: &TextTarget| {
        logic && (surface.modal.is_none() || target.behind_modal) && in_canvas(target)
    };
    surface
        .texts
        .iter()
        .filter(|target| {
            let text = target.text.trim_start_matches("• ");
            text == label
                || text.ends_with(&format!(" {label}"))
                || text
                    .strip_suffix(" · 2D")
                    .or_else(|| text.strip_suffix(" · 3D"))
                    == Some(label)
        })
        .filter(|target| !only_canvas || in_canvas(target))
        .min_by(|a, b| {
            (a.behind_modal, !only_canvas && on_canvas(a))
                .cmp(&(b.behind_modal, !only_canvas && on_canvas(b)))
                .then(a.rect.top().total_cmp(&b.rect.top()))
        })
        .map(|target| target.rect.center())
}

struct IdleProbe {
    deadline: Instant,
    measuring: bool,
    frames: usize,
}

fn wake_after(ctx: &egui::Context, duration: Duration) {
    // An inactive Windows viewport may defer repaint_after timers. This one-shot event-loop
    // wake is excluded from the measured frame count and never touches OS input or focus.
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(duration);
        ctx.request_repaint();
    });
}

struct NativeQa {
    camera_measurement: Option<camera_authoring::Measurement>,
    camera_expected: Option<(oxy_core::camera_authoring::CameraField, f32)>,
    editor: Editor,
    actions: VecDeque<Action>,
    events: VecDeque<Vec<Event>>,
    surface: Surface,
    report: Arc<Mutex<Report>>,
    output: PathBuf,
    start: Instant,
    wait: usize,
    missing: usize,
    pending_shot: Option<String>,
    shot_wait: Option<(&'static str, Instant)>,
    base: Option<Snapshot>,
    before_paint: Option<Snapshot>,
    after_paint: Option<Snapshot>,
    created: Option<Id>,
    initial_entities: usize,
    hierarchy_base: Option<Snapshot>,
    camera_before: Option<oxy_render::CameraState>,
    idle: Option<IdleProbe>,
    /// Physical size requested by ResizePhysical, and when to give up waiting for it.
    resize: Option<(Vec2, Instant)>,
    texture_original: Option<(Id, usize, oxy_core::painting::PaintImage)>,
    texture_base: Option<Snapshot>,
    saved_before_draft: Option<Vec<u8>>,
    finished: bool,
    ux_viewport: Option<Rect>,
    paint_faces: Option<(u32, u32)>,
    /// The faces of the UV flow that are alone on the image, each an island.
    uv_singles: Vec<u32>,
    paint_uploads: u64,
    held_until: Option<(Key, Instant)>,
    /// Until when WaitSeconds waits.
    rest_until: Option<Instant>,
    click_candidate: Option<(&'static str, Pos2, Instant)>,
    /// Whether the game held the cursor in the last frame.
    cursor_captured: bool,
    /// The editor sees its window without focus, as when the person works in another window.
    unfocused: bool,
    /// Whether the editor was last told its window has the focus (egui's WindowFocused).
    told_focused: bool,
    /// The modifiers a held drag keeps down in the frames with no input of their own.
    held_modifiers: Modifiers,
    /// The game time when the flow took the focus away.
    focus_time: Option<f64>,
    /// The folder of the project the flow checks, kept once the editor leaves it.
    qa_root: Option<PathBuf>,
    /// The triangles of the folded face and the undo depth before its diagonal is swapped.
    fold_before: Option<(Vec<[u32; 3]>, usize)>,
    /// The piece and the selection before the orientation disc is clicked.
    selection_before_views: Option<(Option<Id>, Vec<Id>)>,
    /// The undo depth before the mesh operation being checked.
    undo_mark: usize,
    /// The file from another program that hovers the window, and the one dropped on it in the
    /// next frame.
    hovered_file: Option<PathBuf>,
    dropped_file: Option<PathBuf>,
    /// The animation flow's zoom and count of ghost computations, from the last check.
    anim_zoom: Option<f32>,
    anim_ghosts: usize,
    /// A mesh kept by the proportional and curve flows to compare with later.
    mesh_before: Option<oxy_core::geometry::EditableMesh>,
    /// The automatic radius of the edição proporcional when the layout matrix turned it on.
    radius_before: Option<f32>,
    mesh_after: Option<oxy_core::geometry::EditableMesh>,
    /// The curve flow's sampled line or points, kept to compare with later.
    curve_before: Vec<glam::Vec2>,
}

impl NativeQa {
    fn new(
        cc: &eframe::CreationContext<'_>,
        project: PathBuf,
        output: PathBuf,
        report: Arc<Mutex<Report>>,
    ) -> Self {
        let _ = crate::icons::qa_control_rect(&cc.egui_ctx, "");
        let mut editor = Editor::new(cc);
        editor.open(project);
        let initial_entities = editor.scene().entities.len();
        let mut actions = VecDeque::from([
            Action::Check("lazy_open"),
            Action::Screenshot("editor-scene.png"),
            Action::Click("+ Objeto"),
            Action::Click("Retângulo"),
            Action::Key(Key::Enter, false),
            Action::Check("created"),
            Action::Check("gizmo_baseline"),
            Action::GizmoX,
            Action::Check("gizmo_moved"),
            Action::Key(Key::Z, true),
            Action::Check("gizmo_undo"),
            Action::Click("Lógica"),
            Action::Screenshot("graph-empty.png"),
            Action::Click("Ao iniciar cena"),
            Action::Click("Buscar nó…"),
            Action::Text("Mensagem"),
            Action::Click("Mensagem de diagnóstico"),
            Action::DragNode("Mensagem de diagnóstico"),
            Action::ConnectPorts,
            Action::Check("graph_connected"),
            Action::Click("Validar"),
            Action::Screenshot("graph.png"),
            Action::Key(Key::Delete, false),
            Action::Check("node_deleted"),
            Action::Key(Key::Z, true),
            Action::Check("node_undo"),
            Action::Click("Cena"),
            Action::Check("play_baseline"),
            Action::Click("Jogar"),
            Action::Check("playing"),
            Action::Hold(Key::D, 24),
            Action::Check("game_moved"),
            Action::Screenshot("game.png"),
            Action::Click("Lógica"),
            Action::Check("left_game_paused"),
            Action::Click("Cena"),
            Action::Check("return_still_paused"),
            Action::Click("Retomar"),
            Action::Check("playing"),
            Action::Key(Key::Escape, false),
            Action::Check("escape_paused"),
            Action::Click("Parar"),
            Action::Check("stop_isolated"),
            Action::Resize(Vec2::new(920., 600.)),
            Action::Screenshot("editor-small.png"),
            Action::Resize(Vec2::new(1440., 900.)),
            Action::Click("A · Sala de plataforma 2D"),
            Action::Click("B · Oficina 3D e golpe articulado"),
            Action::Check("scene_3d"),
            Action::SelectEntity("Tronco · textura pintável"),
            Action::Click("Estúdio"),
            Action::Check("studio_isolated"),
            Action::Click("Pintura"),
            Action::OptionalClick("Ferramentas"),
            Action::OptionalClick("Pintar"),
            Action::Click("Visualização"),
            Action::Click("Enquadrar seleção"),
            Action::Check("texture_copy_baseline"),
            Action::OptionalClick("Criar cópia independente"),
            Action::Check("texture_copied"),
            Action::Check("paint_baseline"),
            Action::Paint,
            Action::Check("paint_changed"),
            Action::Screenshot("studio-paint.png"),
            Action::Key(Key::Z, true),
            Action::Check("paint_undo"),
            Action::Key(Key::Y, true),
            Action::Check("paint_redo"),
            Action::Key(Key::S, true),
            // The first save of the old example organizes it in folders, as the person chooses.
            Action::Click("Organizar e salvar"),
            Action::Check("saved_roundtrip"),
            Action::Check("texture_controls_baseline"),
            Action::OptionalClick("Pintar"),
            Action::Click("Textura"),
            Action::Click("Localizar na biblioteca"),
            Action::Key(Key::Escape, false),
            Action::DeleteTextureAsset,
            Action::Click("Excluir…"),
            // A new egui window is measured invisibly on its first frame.
            Action::Wait(4),
            Action::Check("texture_reference_blocked"),
            Action::Screenshot("texture-reference.png"),
            Action::Click("Cancelar"),
            Action::OptionalClick("Pintar"),
            Action::Click("Textura"),
            Action::Click("Remover textura"),
            Action::Key(Key::Escape, false),
            Action::Check("texture_unlinked"),
            Action::Key(Key::Z, true),
            Action::Check("texture_unlink_undo"),
            Action::Click("Modelagem"),
            Action::Screenshot("studio-3d.png"),
            Action::Click("Voltar à cena"),
            Action::SelectEntity("Boneco · modelo por peças"),
            Action::Click("Estúdio"),
            Action::Click("Animação"),
            Action::Check("animation_baseline"),
            Action::Click("▶ Reproduzir"),
            Action::Wait(16),
            Action::Check("animation_preview"),
            Action::Screenshot("animation.png"),
            Action::Resize(Vec2::new(920., 600.)),
            Action::OptionalClick("Ferramentas"),
            Action::OptionalClick("Pintar"),
            Action::Click("Visualização"),
            Action::Click("Enquadrar seleção"),
            Action::Screenshot("animation-small.png"),
            Action::Check("animation_small_layout"),
            Action::Click("+ Quadro-chave"),
            Action::Check("key_created"),
            Action::Key(Key::Z, true),
            Action::Check("animation_preview"),
            Action::Resize(Vec2::new(1440., 900.)),
            Action::Click("Modelo"),
            Action::Click("Pose-base"),
            Action::Key(Key::Escape, false),
            Action::Click("+ Quadro-chave"),
            Action::Check("key_created"),
            Action::Scroll("Quadro-chave", -460.),
            Action::Click("Copiar quadro"),
            Action::SelectEntity("Cabeça"),
            Action::Click("Colar quadro"),
            Action::Check("key_pasted"),
            Action::Key(Key::S, true),
            Action::Check("saved_roundtrip"),
            Action::Click("Cena"),
            Action::Click("B · Oficina 3D e golpe articulado"),
            Action::Click("C · Carta, custo, energia e alvo"),
            Action::Check("play_baseline"),
            Action::Click("Jogar"),
            Action::Check("playing"),
            Action::Card,
            Action::Check("card_one"),
            Action::Card,
            Action::Check("card_two"),
            Action::Card,
            Action::Check("card_three"),
            Action::Card,
            Action::Check("card_four"),
            Action::Screenshot("card.png"),
            Action::Click("Parar"),
            Action::Check("stop_isolated"),
        ]);
        actions.extend([
            Action::Click("Criar cena"),
            Action::Click("Cena 3D"),
            Action::Click("Criar cena"),
            Action::Click("+ Objeto"),
            Action::Click("Cubo"),
            Action::Key(Key::Enter, false),
            Action::Key(Key::F2, false),
            Action::Key(Key::A, true),
            Action::Text("Peça A"),
            Action::Key(Key::S, true),
            Action::Check("rename_saved_inline"),
            Action::Key(Key::Enter, false),
            Action::Check("renamed_a"),
            Action::Key(Key::Z, true),
            Action::Check("rename_undo"),
            Action::Key(Key::Y, true),
            Action::Check("renamed_a"),
            Action::GizmoDelta(75.),
            Action::Click("+ Objeto"),
            Action::Click("Cubo"),
            Action::Key(Key::Enter, false),
            Action::Key(Key::F2, false),
            Action::Key(Key::A, true),
            Action::Text("Peça B"),
            Action::Key(Key::Enter, false),
            Action::GizmoDelta(-75.),
            Action::Click("+ Objeto"),
            Action::Click("Grupo vazio"),
            Action::Key(Key::F2, false),
            Action::Key(Key::A, true),
            Action::Text("Articulação"),
            Action::Key(Key::Enter, false),
            Action::Click("+ Objeto"),
            Action::Click("Grupo vazio"),
            Action::Key(Key::F2, false),
            Action::Key(Key::A, true),
            Action::Text("Montagem"),
            Action::Key(Key::Enter, false),
            Action::Check("hierarchy_baseline"),
            Action::Reparent("Peça A", "Articulação"),
            Action::Reparent("Peça B", "Articulação"),
            Action::Check("pieces_parented"),
            Action::Reparent("Articulação", "Montagem"),
            Action::Check("group_parented"),
            Action::Reparent("Articulação", "Raiz da cena"),
            Action::Check("group_root"),
            Action::SelectEntity("Peça A"),
            Action::ControlSelect("Peça B"),
            Action::Check("multi_baseline"),
            Action::Key(Key::W, false),
            Action::GizmoX,
            Action::Check("multi_move"),
            Action::Key(Key::Z, true),
            Action::Check("multi_undo"),
            Action::Key(Key::E, false),
            Action::GizmoX,
            Action::Check("multi_rotate"),
            Action::Key(Key::Z, true),
            Action::Check("multi_undo"),
            Action::Key(Key::R, false),
            Action::GizmoX,
            Action::Check("multi_scale"),
            Action::Key(Key::Z, true),
            Action::Check("multi_undo"),
            Action::GizmoUniform,
            Action::Check("multi_scale_uniform"),
            Action::Key(Key::Z, true),
            Action::Check("multi_undo"),
            Action::Screenshot("multi-selection.png"),
            Action::Check("focus_baseline"),
            Action::DoubleEntity("Articulação"),
            Action::Check("focused_group"),
            Action::Click("Estúdio"),
            Action::Click("Animação"),
            Action::Click("+ Nova animação"),
            Action::Key(Key::A, true),
            Action::Text("Parado"),
            Action::Key(Key::Enter, false),
            Action::Click("+ Quadro-chave"),
            Action::SelectEntity("Peça A"),
            Action::Click("+ Quadro-chave"),
            Action::SelectEntity("Articulação"),
            Action::Click("+ Nova animação"),
            Action::Key(Key::A, true),
            Action::Text("Ataque"),
            Action::Key(Key::Enter, false),
            Action::Click("+ Quadro-chave"),
            Action::Check("authored_clips"),
            Action::EditValue("Cursor", "0.5"),
            Action::Key(Key::W, false),
            Action::Check("draft_baseline"),
            Action::GizmoDelta(35.),
            Action::Check("group_draft"),
            Action::Key(Key::S, true),
            Action::Check("draft_save_refused"),
            // The scene picker lives in the Scene's Hierarchy, outside the isolated Studio.
            Action::Click("Voltar à cena"),
            Action::Click("Nova cena"),
            Action::Click("A · Sala de plataforma 2D"),
            Action::Check("draft_scene_refused"),
            Action::Click("Estúdio"),
            Action::Click("+ Quadro-chave"),
            Action::Check("group_key"),
            Action::Screenshot("group-animation.png"),
            Action::Click("Animação em edição"),
            Action::Click("Duplicar animação"),
            Action::Check("clip_duplicated"),
            Action::Key(Key::S, true),
            Action::Check("saved_roundtrip"),
            Action::Click("Cena"),
            Action::Click("Nova cena"),
            Action::Click("B · Oficina 3D e golpe articulado"),
            Action::SelectEntity("Boneco · modelo por peças"),
            Action::Click("Estúdio"),
            Action::Click("Animação"),
            Action::Check("clip_reference_baseline"),
            Action::Context("Animação em edição"),
            Action::Click("Excluir animação"),
            Action::Check("clip_reference_blocked"),
            Action::Screenshot("animation-reference.png"),
            Action::Click("Entendi"),
            Action::Click("Cena"),
            Action::Idle,
        ]);
        Self {
            camera_measurement: None,
            camera_expected: None,
            editor,
            actions,
            events: VecDeque::new(),
            surface: Surface::default(),
            report,
            output,
            start: Instant::now(),
            wait: 15,
            resize: None,
            missing: 0,
            pending_shot: None,
            shot_wait: None,
            base: None,
            before_paint: None,
            after_paint: None,
            created: None,
            initial_entities,
            hierarchy_base: None,
            camera_before: None,
            idle: None,
            texture_original: None,
            texture_base: None,
            saved_before_draft: None,
            finished: false,
            ux_viewport: None,
            paint_faces: None,
            uv_singles: Vec::new(),
            paint_uploads: 0,
            held_until: None,
            rest_until: None,
            click_candidate: None,
            cursor_captured: false,
            unfocused: false,
            told_focused: true,
            held_modifiers: Modifiers::NONE,
            focus_time: None,
            qa_root: None,
            fold_before: None,
            selection_before_views: None,
            undo_mark: 0,
            hovered_file: None,
            dropped_file: None,
            anim_zoom: None,
            anim_ghosts: 0,
            mesh_before: None,
            radius_before: None,
            mesh_after: None,
            curve_before: Vec::new(),
        }
    }

    /// Where the point `at` of the plane of the curve being drawn shows in the scene view.
    fn plane_position(&self, at: [f32; 2]) -> Result<Pos2, String> {
        let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
        let curve = self
            .editor
            .qa_curve(rect)
            .ok_or("Nenhuma curva em desenho")?;
        let (origin, right, up, _) = curve.frame.ok_or("A curva ainda não tem plano")?;
        self.world_position((origin + right * at[0] + up * at[1]).to_array())
    }

    /// Where the point `world` of the scene shows in the scene view.
    fn world_position(&self, world: [f32; 3]) -> Result<Pos2, String> {
        let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
        oxy_render::collider_debug::project(&self.editor.camera, rect, glam::Vec3::from(world))
            .filter(|p| rect.contains(*p))
            .ok_or("Ponto fora do viewport".into())
    }

    /// Presses at `source` and moves to `target`, holding the button.
    fn drag_hold(&mut self, source: Pos2, target: Pos2) {
        self.events.push_back(vec![Event::PointerMoved(source)]);
        self.events.push_back(vec![Event::PointerButton {
            pos: source,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        for index in 1..=8 {
            self.events.push_back(vec![Event::PointerMoved(
                source.lerp(target, index as f32 / 8.),
            )]);
        }
    }

    /// The file `file`, by its path from the project's folder, hovers the window from another
    /// program, with the pointer at `at`.
    fn hover_file(&mut self, file: &str, at: Pos2) -> Result<(), String> {
        let root = self
            .editor
            .path
            .as_deref()
            .and_then(Path::parent)
            .ok_or("O projeto não tem pasta")?;
        self.hovered_file = Some(root.join(file));
        self.events.push_back(vec![Event::PointerMoved(at)]);
        Ok(())
    }

    fn fail(&mut self, ctx: &egui::Context, message: String) {
        let labels = self
            .surface
            .texts
            .iter()
            .map(|text| format!("{:?}: {}", text.rect, text.text))
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(self.output.join("native-qa-labels.txt"), labels);
        self.report.lock().unwrap().error = Some(message);
        self.finished = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn find(&self, label: &str, canvas: bool) -> Option<Pos2> {
        pick_text(
            &self.surface,
            label,
            canvas,
            self.editor.tab == crate::app::Tab::Logic,
        )
        .or_else(|| {
            (!canvas)
                .then(|| self.editor.qa_icon_rect(label))
                .flatten()
                .map(|r| r.center())
        })
    }

    fn click(&mut self, position: Pos2) {
        self.click_with(position, PointerButton::Primary, Modifiers::NONE);
    }

    fn click_with(&mut self, position: Pos2, button: PointerButton, modifiers: Modifiers) {
        self.events.push_back(vec![Event::PointerMoved(position)]);
        self.events.push_back(vec![Event::PointerButton {
            pos: position,
            button,
            pressed: true,
            modifiers,
        }]);
        self.events.push_back(vec![Event::PointerButton {
            pos: position,
            button,
            pressed: false,
            modifiers,
        }]);
        self.events.push_back(vec![]);
    }

    /// Where the point `local` of the selected piece is drawn in the window.
    fn component_point(&self, local: [f32; 3]) -> Result<Pos2, String> {
        let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
        let id = self.editor.selected.as_ref().ok_or("Peça ausente")?;
        let world = self.editor.scene().world_matrix(id)?;
        oxy_render::collider_debug::project(
            &self.editor.camera,
            rect,
            world.transform_point3(glam::Vec3::from(local)),
        )
        .ok_or("Ponto fora da projeção".into())
    }

    /// Hierarchy rows register their rect under "Objeto: <name>".
    fn entity_position(&self, label: &str) -> Option<Pos2> {
        self.editor
            .qa_icon_rect(&format!("Objeto: {label}"))
            .map(|rect| rect.center())
    }

    fn key(&mut self, key: Key, control: bool) {
        let modifiers = Modifiers {
            ctrl: control,
            command: control,
            ..Modifiers::NONE
        };
        for pressed in [true, false] {
            self.events.push_back(vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.events.push_back(vec![Event::PointerMoved(from)]);
        self.events.push_back(vec![Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        for index in 1..=6 {
            self.events
                .push_back(vec![Event::PointerMoved(from.lerp(to, index as f32 / 6.))]);
        }
        self.events.push_back(vec![Event::PointerButton {
            pos: to,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
    }

    fn check(&mut self, label: &str) -> Result<(), String> {
        if label.starts_with("patch_") {
            return self.check_body_patch(label);
        }
        if label.starts_with("v032_") {
            return self.check_camera_authoring(label);
        }
        if label.starts_with("i031_") {
            return self.check_inspector(label);
        }
        if label.starts_with("lab3d_") {
            return self.check_movement_lab(label);
        }
        if label.starts_with("camera3d_") {
            return self.check_cameras(label);
        }
        if label.starts_with("fp_") || label.starts_with("posture3d_") {
            return self.check_first_person(label);
        }
        if label.starts_with("phys_") {
            return self.check_physics(label);
        }
        if label.starts_with("f7_") {
            return self.check_final_flow(label);
        }
        if label.starts_with("l7_") {
            return self.check_layout(label);
        }
        if label.starts_with("m6_") {
            return self.check_paint_mesh(label);
        }
        if label.starts_with("est_") {
            return self.check_studio(label);
        }
        if label.starts_with("pec_") {
            return self.check_pieces(label);
        }
        if label.starts_with("r6_") {
            return self.check_recipes(label);
        }
        if label.starts_with("m5_") {
            return self.check_cuts(label);
        }
        if label.starts_with("m4_") {
            return self.check_modeling(label);
        }
        if label.starts_with("m3_") {
            return self.check_mesh(label);
        }
        if label.starts_with("m2_") {
            return self.check_input_guide(label);
        }
        if label.starts_with("ux_") {
            return self.check_ux(label);
        }
        if label.starts_with("agent_") {
            return self.check_agents(label);
        }
        if label.starts_with("var_") {
            return self.check_variables(label);
        }
        if label.starts_with("export_") {
            return self.check_export(label);
        }
        if label.starts_with("pause_") {
            return self.check_pause(label);
        }
        if label.starts_with("lib8") {
            return self.check_library_dialogs(label);
        }
        if label.starts_with("lib7_") || label.starts_with("lib12_") {
            return self.check_library(label);
        }
        if label.starts_with("sc7_") {
            return self.check_scripts(label);
        }
        if label.starts_with("gs7_") {
            return self.check_guide_scripts(label);
        }
        if label.starts_with("fc7_") {
            return self.check_focus(label);
        }
        let ensure = |condition: bool, message: &str| {
            if condition {
                Ok(())
            } else {
                Err(format!("{label}: {message}"))
            }
        };
        match label {
            "home_start" => {
                ensure(
                    self.editor.path.is_none(),
                    "Inicialização abriu projeto implicitamente",
                )?;
                for label in [
                    "Novo projeto",
                    "Abrir projeto",
                    "PROJETOS RECENTES",
                    "Projeto de exemplo",
                    "OXY Parkour",
                ] {
                    ensure(
                        self.surface.texts.iter().any(|t| t.text == label),
                        "Comando ausente na tela inicial",
                    )?;
                }
                // The parkour comes first among the examples; the two in nodes carry the seal
                // "Nós (legado)" in their card, on the title line, the parkour none. In a
                // narrow window two cards share a line.
                let at = |label: &str| {
                    self.surface
                        .texts
                        .iter()
                        .find(|t| t.text == label)
                        .map(|t| t.rect)
                };
                let seals: Vec<Rect> = self
                    .surface
                    .texts
                    .iter()
                    .filter(|t| t.text == "Nós (legado)")
                    .map(|t| t.rect)
                    .collect();
                let parkour = at("OXY Parkour").ok_or("OXY Parkour ausente na tela inicial")?;
                let sample =
                    at("Projeto de exemplo").ok_or("Projeto de exemplo ausente na tela inicial")?;
                ensure(
                    parkour.top() < sample.top()
                        || (parkour.top() == sample.top() && parkour.left() < sample.left()),
                    "OXY Parkour não é o primeiro exemplo da tela inicial",
                )?;
                let card = |title: &str| {
                    self.editor
                        .qa_icon_rect(title)
                        .ok_or(format!("Sem o cartão {title}"))
                };
                ensure(
                    seals.len() == 2,
                    "A tela inicial não mostra dois selos Nós (legado)",
                )?;
                for title in ["Projeto de exemplo", "Laboratório 3D · movimento"] {
                    let rect = at(title).ok_or("Exemplo em nós ausente na tela inicial")?;
                    let card = card(title)?;
                    ensure(
                        seals.iter().any(|seal| {
                            card.contains_rect(*seal)
                                && (seal.center().y - rect.center().y).abs() < 4.
                                && seal.left() > rect.right()
                        }),
                        "Exemplo em nós sem o selo Nós (legado)",
                    )?;
                }
                let card = card("OXY Parkour")?;
                ensure(
                    !seals.iter().any(|seal| card.intersects(*seal)),
                    "O OXY Parkour mostra o selo Nós (legado)",
                )?;
                Ok(())
            }
            "home_new" => {
                ensure(
                    self.editor.scene().entities.is_empty() && self.editor.path.is_none(),
                    "Novo projeto não abriu uma cena vazia",
                )?;
                ensure(
                    self.surface.texts.iter().any(|t| t.text == "Projeto"),
                    "Editor não está acessível",
                )
            }
            "home_example" => {
                ensure(
                    self.editor.state.project.scenes.len() == 3,
                    "Exemplos não abriram",
                )?;
                let root = self.editor.root();
                let original =
                    std::fs::read(root.join("project.oxy.json")).map_err(|e| e.to_string())?;
                let target = std::env::temp_dir()
                    .join(format!("oxy-portable-{}", new_id()))
                    .join("Minha cópia OXY/project.oxy.json");
                oxy_core::persistence::save_cached_copy(
                    &target,
                    &self.editor.state.project,
                    &mut self.editor.state.images,
                    &root,
                )?;
                ensure(
                    std::fs::read(root.join("project.oxy.json")).unwrap() == original,
                    "Exemplo original foi alterado",
                )?;
                self.editor.open(target);
                ensure(
                    self.editor.state.project.scenes.len() == 3,
                    "Cópia perdeu cenas",
                )
            }
            "home_parkour" => {
                let project = &self.editor.state.project;
                ensure(
                    project.name == "OXY Parkour" && project.scenes.len() == 2,
                    "O parkour não abriu",
                )?;
                let root = self.editor.root();
                ensure(
                    root.starts_with(std::env::temp_dir()),
                    "O parkour não abriu como cópia",
                )?;
                ensure(
                    project
                        .assets
                        .iter()
                        .filter(|a| a.kind == oxy_core::document::AssetKind::Audio)
                        .all(|a| root.join(&a.path).is_file()),
                    "A cópia do parkour ficou sem os sons",
                )?;
                // The parkour is in folders and runs on scripts: the copy takes every file of
                // the folders (sounds and models in their files) and every script of the tree,
                // each at its path, and nothing that stays out of a project.
                ensure(
                    project.layout == oxy_core::document::Layout::Tree
                        && project.assets.iter().all(|a| root.join(&a.path).is_file()),
                    "A cópia do parkour não está nas pastas do exemplo",
                )?;
                let scripts =
                    oxy_core::persistence::load_scripts(&root).map_err(|e| e.to_string())?;
                let attached = oxy_core::script::attached_paths(project);
                ensure(
                    !attached.is_empty()
                        && scripts.unreadable.is_empty()
                        && attached.iter().all(|path| scripts.files.contains_key(path)),
                    "A cópia do parkour ficou sem os scripts",
                )?;
                let outside = portable::outside_project(&root).map_err(|e| e.to_string())?;
                if !outside.is_empty() {
                    return Err(format!(
                        "{label}: a cópia do parkour levou o que fica fora do projeto: {}",
                        outside.join(", ")
                    ));
                }
                // Already in folders: an example's copy saves in a new folder as it is, and
                // "Organizar o projeto em pastas" never opens for it.
                ensure(
                    !self.editor.organize_first(),
                    "Salvar a cópia do parkour pediria para organizá-la em pastas",
                )
            }
            "home_recent" => ensure(
                self.editor
                    .path
                    .as_ref()
                    .is_some_and(|p| p.parent().unwrap().ends_with("Minha cópia OXY")),
                "Clique no projeto recente não reabriu a cópia",
            ),
            "home_bad_open" => {
                let before = self.editor.state.project.clone();
                self.editor
                    .open(self.output.join("arquivo-inexistente.oxy.json"));
                ensure(
                    self.editor.state.project == before,
                    "Abertura inválida substituiu o documento",
                )
            }
            "selected_group_collider" => {
                ensure(
                    self.surface.texts.iter().any(|t| {
                        t.text.contains("Colisor sólido") && t.text.contains("Personagem")
                    }),
                    "Caixa do grupo não tem identificação visível",
                )?;
                let id = self.editor.selected.as_deref().ok_or("Sem seleção")?;
                ensure(
                    oxy_core::runtime::collider_box(self.editor.scene(), id)
                        == Some(oxy_core::spatial::collider_bounds(self.editor.scene(), id)?),
                    "Depuração diverge da física",
                )?;
                Ok(())
            }
            "animation_small_layout" => {
                let viewport = self
                    .surface
                    .native_viewport
                    .ok_or("Viewport nativo da animação não encontrado")?;
                self.report.lock().unwrap().steps.push(format!(
                    "Animação 920×600: viewport {:.0}×{:.0} pontos",
                    viewport.width(),
                    viewport.height()
                ));
                ensure(
                    viewport.width() >= 160. && viewport.height() >= 90.,
                    &format!(
                        "Viewport pequeno demais para editar: {:.0}×{:.0}",
                        viewport.width(),
                        viewport.height()
                    ),
                )?;
                ensure(
                    self.find("Linha do tempo", false).is_some()
                        && self.find("+ Quadro-chave", false).is_some()
                        && self.find("Cursor", false).is_some(),
                    "Linha do tempo, cursor e criação de quadro devem permanecer acessíveis em 920×600",
                )
            }
            "rename_saved_inline" => {
                let id = self
                    .editor
                    .selected
                    .as_deref()
                    .ok_or("Seleção de rename ausente")?;
                let project = oxy_core::persistence::load_project(
                    self.editor.path.as_deref().ok_or("Arquivo ausente")?,
                )?;
                ensure(
                    project
                        .scene(&self.editor.scene_id)
                        .and_then(|scene| scene.entity(id))
                        .is_some_and(|entity| entity.name == "Peça A"),
                    "Ctrl+S durante F2 deve gravar o nome digitado antes de Enter",
                )
            }
            "rename_undo" => ensure(
                self.editor.scene().entities.len() == 1
                    && self
                        .editor
                        .selected
                        .as_deref()
                        .and_then(|id| self.editor.scene().entity(id))
                        .is_some_and(|entity| entity.name == "Cubo"),
                "Undo após salvar rename deve recuperar o nome anterior sem remover a peça",
            ),
            "lazy_open" => ensure(
                self.editor.state.images.is_empty() && self.editor.state.images.decode_count() == 0,
                "Abrir projeto não deve decodificar todos os PNGs para a cache de pintura",
            ),
            "texture_copy_baseline" => {
                let id = self
                    .editor
                    .selected
                    .as_deref()
                    .and_then(|id| self.editor.scene().entity(id))
                    .and_then(|entity| entity.material.texture.as_ref())
                    .ok_or("Textura compartilhada ausente")?;
                let image = self
                    .editor
                    .state
                    .images
                    .get(id)
                    .ok_or("Abrir Pintura deve carregar apenas os pixels necessários")?
                    .clone();
                ensure(
                    oxy_core::editing::asset_references(&self.editor.state.project, id).len() > 1,
                    "A textura original deve possuir vínculos compartilhados",
                )?;
                self.texture_original =
                    Some((id.clone(), self.editor.state.project.assets.len(), image));
                Ok(())
            }
            "texture_copied" => {
                let (original, count, pixels) = self
                    .texture_original
                    .as_ref()
                    .ok_or("Baseline de textura ausente")?;
                let id = self
                    .editor
                    .selected
                    .as_deref()
                    .and_then(|id| self.editor.scene().entity(id))
                    .and_then(|entity| entity.material.texture.as_ref())
                    .ok_or("Cópia de textura ausente")?;
                ensure(
                    id != original && self.editor.state.project.assets.len() == count + 1,
                    "Cópia independente precisa de novo recurso/ID",
                )?;
                ensure(
                    self.editor.state.images.get(id) == Some(pixels),
                    "Cópia independente deve preservar os pixels originais",
                )?;
                ensure(
                    self.editor.state.project.asset(original).is_some(),
                    "Cópia não pode remover o recurso original",
                )
            }
            "texture_controls_baseline" => {
                self.texture_base = Some(self.editor.state.clone());
                if let Some((original, _, pixels)) = &self.texture_original {
                    let asset = self
                        .editor
                        .state
                        .project
                        .asset(original)
                        .ok_or("Original perdido")?;
                    let root = self
                        .editor
                        .path
                        .as_ref()
                        .and_then(|path| path.parent())
                        .ok_or("Pasta ausente")?;
                    let saved = oxy_core::painting::PaintImage::load(&root.join(&asset.path))?;
                    ensure(
                        &saved == pixels,
                        "Pintar/salvar a cópia não pode modificar o PNG original",
                    )?;
                }
                Ok(())
            }
            "texture_reference_blocked" => {
                ensure(
                    self.texture_base.as_ref() == Some(&self.editor.state),
                    "Excluir textura usada não pode remover o recurso",
                )?;
                ensure(
                    self.find(
                        "Este recurso ainda está em uso. Remova os vínculos antes de excluí-lo.",
                        false,
                    )
                    .is_some(),
                    "Biblioteca deve explicar bloqueio e listar os vínculos",
                )
            }
            "texture_unlinked" => {
                let current = self
                    .editor
                    .selected
                    .as_deref()
                    .and_then(|id| self.editor.scene().entity(id))
                    .ok_or("Objeto ausente")?;
                ensure(
                    current.material.texture.is_none(),
                    "Remover textura deve limpar o vínculo do objeto",
                )?;
                let before = self.texture_base.as_ref().ok_or("Baseline ausente")?;
                ensure(
                    self.editor.state.project.assets == before.project.assets,
                    "Remover vínculo preserva recursos da biblioteca e arquivos",
                )
            }
            "texture_unlink_undo" => ensure(
                self.texture_base.as_ref() == Some(&self.editor.state),
                "Undo deve restaurar o vínculo e os pixels exatos",
            ),
            "renamed_a" => ensure(
                self.editor
                    .selected
                    .as_deref()
                    .and_then(|id| self.editor.scene().entity(id))
                    .is_some_and(|entity| entity.name == "Peça A"),
                "F2/Enter deve renomear o objeto selecionado na própria hierarquia",
            ),
            "hierarchy_baseline" => {
                ensure(
                    self.editor.scene().entities.len() == 4,
                    "A nova cena deve conter duas peças e dois grupos",
                )?;
                for name in ["Peça A", "Peça B", "Articulação", "Montagem"] {
                    ensure(
                        self.editor
                            .scene()
                            .entities
                            .iter()
                            .any(|entity| entity.name == name),
                        &format!("Renomear não preservou {name}"),
                    )?;
                }
                self.hierarchy_base = Some(self.editor.state.clone());
                Ok(())
            }
            "pieces_parented" | "group_parented" | "group_root" => {
                let scene = self.editor.scene();
                let previous = self
                    .hierarchy_base
                    .as_ref()
                    .and_then(|snapshot| snapshot.project.scene(&scene.id))
                    .ok_or("Baseline de hierarquia ausente")?;
                let group = scene
                    .entities
                    .iter()
                    .find(|entity| entity.name == "Articulação")
                    .ok_or("Grupo ausente")?;
                for name in ["Peça A", "Peça B"] {
                    let piece = scene
                        .entities
                        .iter()
                        .find(|entity| entity.name == name)
                        .ok_or("Peça ausente")?;
                    ensure(
                        piece.parent.as_deref() == Some(&group.id),
                        &format!("DnD não definiu o pai de {name}"),
                    )?;
                    ensure(
                        scene
                            .world_matrix(&piece.id)?
                            .abs_diff_eq(previous.world_matrix(&piece.id)?, 0.0001),
                        &format!("DnD deslocou {name} no mundo"),
                    )?;
                }
                if label == "group_parented" {
                    let outer = scene
                        .entities
                        .iter()
                        .find(|entity| entity.name == "Montagem")
                        .ok_or("Grupo externo ausente")?;
                    ensure(
                        group.parent.as_deref() == Some(&outer.id),
                        "Grupo deve aceitar outro grupo como pai",
                    )?;
                }
                if label == "group_root" {
                    ensure(
                        group.parent.is_none(),
                        "Soltar na raiz deve remover o pai do grupo",
                    )?;
                }
                Ok(())
            }
            "multi_baseline" => {
                ensure(
                    self.editor.selection.ids.len() == 2,
                    "Ctrl+clique deve manter duas peças selecionadas",
                )?;
                self.base = Some(self.editor.state.clone());
                Ok(())
            }
            "multi_move" | "multi_rotate" | "multi_scale" | "multi_scale_uniform" => {
                let scene = self.editor.scene();
                let before = self
                    .base
                    .as_ref()
                    .and_then(|snapshot| snapshot.project.scene(&scene.id))
                    .ok_or("Baseline de seleção ausente")?;
                ensure(
                    self.editor.selection.ids.len() == 2,
                    "Transformar não deve perder seleção múltipla",
                )?;
                let mut translation = None;
                for id in &self.editor.selection.ids {
                    let entity = scene.entity(id).ok_or("Selecionado ausente")?;
                    let old = before
                        .entity(id)
                        .ok_or("Selecionado não estava no baseline")?;
                    match label {
                        "multi_move" => {
                            let delta = glam::Vec3::from(entity.transform.position)
                                - glam::Vec3::from(old.transform.position);
                            ensure(delta.x > 0.01, "W + gizmo deve mover ambas as peças")?;
                            if let Some(expected) = translation {
                                ensure(
                                    delta.abs_diff_eq(expected, 0.0001),
                                    "Deslocamento das peças deve ser igual",
                                )?;
                            }
                            translation = Some(delta);
                        }
                        "multi_rotate" => ensure(
                            (entity.transform.rotation[0] - old.transform.rotation[0]).abs() > 0.01,
                            "E + gizmo deve girar ambas as peças",
                        )?,
                        "multi_scale" => ensure(
                            entity.transform.scale[0] > old.transform.scale[0] * 1.01
                                && (entity.transform.scale[1] - old.transform.scale[1]).abs()
                                    < 0.0001
                                && (entity.transform.scale[2] - old.transform.scale[2]).abs()
                                    < 0.0001,
                            "Alça X deve escalar somente X em ambos os objetos",
                        )?,
                        _ => ensure(
                            entity
                                .transform
                                .scale
                                .iter()
                                .zip(old.transform.scale)
                                .all(|(new, old)| new > &(old * 1.01)),
                            "A alça central deve escalar o conjunto proporcionalmente",
                        )?,
                    }
                }
                Ok(())
            }
            "multi_undo" => ensure(
                self.base.as_ref() == Some(&self.editor.state),
                "Undo deve restaurar todo o gesto da seleção múltipla",
            ),
            "focus_baseline" => {
                self.camera_before = Some(self.editor.camera.clone());
                self.base = Some(self.editor.state.clone());
                Ok(())
            }
            "focused_group" => {
                ensure(
                    self.base.as_ref() == Some(&self.editor.state),
                    "Enquadrar não pode alterar documentos",
                )?;
                let previous = self
                    .camera_before
                    .as_ref()
                    .ok_or("Câmera anterior ausente")?;
                ensure(
                    !self
                        .editor
                        .camera
                        .matrix([700, 500])
                        .abs_diff_eq(previous.matrix([700, 500]), 0.0001),
                    "Duplo clique deve enquadrar o grupo",
                )?;
                ensure(
                    self.editor.selection.ids.len() == 1
                        && self
                            .editor
                            .selected
                            .as_deref()
                            .and_then(|id| self.editor.scene().entity(id))
                            .is_some_and(|entity| entity.name == "Articulação"),
                    "Duplo clique deve selecionar o grupo",
                )
            }
            "authored_clips" => {
                let owner = self
                    .editor
                    .studio
                    .owner
                    .as_deref()
                    .and_then(|id| self.editor.scene().entity(id))
                    .ok_or("Modelo de animação ausente")?;
                ensure(
                    owner.name == "Articulação",
                    "O grupo deve possuir as animações criadas",
                )?;
                ensure(
                    owner.clips.len() == 2,
                    "A lista deve conter duas animações novas",
                )?;
                let idle = owner
                    .clips
                    .iter()
                    .find(|clip| clip.name == "Parado")
                    .ok_or("Animação Parado ausente")?;
                ensure(
                    idle.tracks.len() == 2,
                    "Parado deve conter quadros da raiz e de uma peça",
                )?;
                ensure(
                    owner
                        .clips
                        .iter()
                        .any(|clip| clip.name == "Ataque" && clip.tracks.len() == 1),
                    "Ataque deve conter um quadro da raiz",
                )
            }
            "draft_baseline" => {
                ensure(
                    (self.editor.studio.animation.time - 0.5).abs() < 0.001,
                    "Editar o cursor numérico deve produzir 0,5 s",
                )?;
                self.base = Some(self.editor.state.clone());
                self.saved_before_draft = Some(
                    std::fs::read(self.editor.path.as_ref().ok_or("Arquivo ausente")?)
                        .map_err(|error| error.to_string())?,
                );
                Ok(())
            }
            "draft_save_refused" => {
                let current = std::fs::read(self.editor.path.as_ref().ok_or("Arquivo ausente")?)
                    .map_err(|error| error.to_string())?;
                ensure(
                    self.saved_before_draft.as_ref() == Some(&current),
                    "Salvar deve preservar o arquivo anterior enquanto há pose provisória",
                )?;
                ensure(
                    !self.editor.studio.animation.drafts.is_empty()
                        && self
                            .editor
                            .console
                            .messages
                            .iter()
                            .any(|message| message.contains("pose provisória")),
                    "Recusa de salvamento precisa explicar a pose provisória pendente",
                )
            }
            "draft_scene_refused" => ensure(
                self.editor.scene().name == "Nova cena"
                    && !self.editor.studio.animation.drafts.is_empty(),
                "Trocar de cena deve preservar o rascunho e manter a cena atual",
            ),
            "group_draft" => {
                ensure(
                    self.base.as_ref() == Some(&self.editor.state),
                    "A pose provisória não pode modificar a pose-base ou o clip",
                )?;
                ensure(
                    !self.editor.studio.animation.drafts.is_empty(),
                    "Gizmo no Estúdio deve criar pose provisória",
                )?;
                let preview = self.editor.animation_preview();
                for name in ["Peça A", "Peça B"] {
                    let entity = self
                        .editor
                        .scene()
                        .entities
                        .iter()
                        .find(|entity| entity.name == name)
                        .ok_or("Filho ausente")?;
                    ensure(
                        !preview
                            .world_matrix(&entity.id)?
                            .abs_diff_eq(self.editor.scene().world_matrix(&entity.id)?, 0.001),
                        "Filhos devem acompanhar o grupo na pose provisória",
                    )?;
                }
                Ok(())
            }
            "group_key" => {
                ensure(
                    self.editor.studio.animation.drafts.is_empty(),
                    "Gravar quadro deve consumir a pose provisória",
                )?;
                let owner = self
                    .editor
                    .studio
                    .owner
                    .as_deref()
                    .and_then(|id| self.editor.scene().entity(id))
                    .ok_or("Modelo ausente")?;
                let clip = owner
                    .clips
                    .iter()
                    .find(|clip| clip.name == "Ataque")
                    .ok_or("Clip ausente")?;
                ensure(
                    clip.tracks.iter().any(|track| {
                        track.target == owner.id
                            && track.keyframes.len() == 2
                            && track
                                .keyframes
                                .iter()
                                .any(|key| (key.time - 0.5).abs() < 0.001)
                    }),
                    "Ataque deve salvar os dois quadros da articulação",
                )?;
                let before = self
                    .base
                    .as_ref()
                    .and_then(|snapshot| snapshot.project.scene(&self.editor.scene_id))
                    .and_then(|scene| scene.entity(&owner.id))
                    .ok_or("Pose-base ausente")?;
                ensure(
                    owner.transform == before.transform,
                    "Gravar animação preserva transform da pose-base",
                )
            }
            "clip_duplicated" => {
                let owner = self
                    .editor
                    .studio
                    .owner
                    .as_deref()
                    .and_then(|id| self.editor.scene().entity(id))
                    .ok_or("Modelo ausente")?;
                let original = owner
                    .clips
                    .iter()
                    .find(|clip| clip.name == "Ataque")
                    .ok_or("Original ausente")?;
                let copy = owner
                    .clips
                    .iter()
                    .find(|clip| clip.name == "Ataque (cópia)")
                    .ok_or("Cópia ausente")?;
                ensure(
                    owner.clips.len() == 3
                        && original.id != copy.id
                        && original.tracks == copy.tracks
                        && original.events == copy.events,
                    "Duplicar animação deve preservar quadros/eventos em novo ID",
                )
            }
            "clip_reference_baseline" => {
                self.base = Some(self.editor.state.clone());
                Ok(())
            }
            "clip_reference_blocked" => {
                ensure(
                    self.base.as_ref() == Some(&self.editor.state),
                    "Excluir animação referenciada não pode alterar projeto",
                )?;
                ensure(
                    self.find("Animação em uso", false).is_some(),
                    "A exclusão bloqueada deve explicar as referências ao usuário",
                )
            }
            "created" => {
                ensure(
                    self.editor.scene().entities.len() == self.initial_entities + 1,
                    "+ Objeto não criou uma entidade",
                )?;
                self.created = self.editor.selected.clone();
                ensure(self.created.is_some(), "Objeto criado não selecionado")
            }
            "graph_connected" | "node_undo" => {
                let entity = self
                    .editor
                    .scene()
                    .entity(self.created.as_deref().ok_or("Objeto de QA ausente")?)
                    .ok_or("Objeto removido")?;
                ensure(
                    entity.graph.nodes.len() == 2 && entity.graph.edges.len() == 1,
                    "Conexão normal de portas deve produzir 2 nós / 1 aresta",
                )
            }
            "node_deleted" => {
                let entity = self
                    .editor
                    .scene()
                    .entity(self.created.as_deref().ok_or("Objeto de QA ausente")?)
                    .ok_or("Delete excluiu o objeto inteiro")?;
                ensure(
                    entity.graph.nodes.len() == 1 && entity.graph.edges.is_empty(),
                    "Delete deve excluir só o nó selecionado",
                )
            }
            "play_baseline" | "gizmo_baseline" | "animation_baseline" => {
                self.base = Some(self.editor.state.clone());
                Ok(())
            }
            "animation_preview" => ensure(
                self.base.as_ref() == Some(&self.editor.state),
                "Prévia do clip existente não pode escrever a pose-base ou alterar o projeto",
            ),
            "key_created" | "key_pasted" => {
                let owner = self
                    .editor
                    .studio
                    .owner
                    .as_deref()
                    .ok_or("Proprietário de clip ausente")?;
                let current = self
                    .editor
                    .scene()
                    .entity(owner)
                    .ok_or("Objeto animado ausente")?;
                let previous = self
                    .base
                    .as_ref()
                    .and_then(|base| base.project.scene(&self.editor.scene_id))
                    .and_then(|scene| scene.entity(owner))
                    .ok_or("Baseline de animação ausente")?;
                let count = |entity: &oxy_core::document::Entity| {
                    entity
                        .clips
                        .iter()
                        .flat_map(|clip| &clip.tracks)
                        .map(|track| track.keyframes.len())
                        .sum::<usize>()
                };
                let added = if label == "key_created" { 1 } else { 2 };
                ensure(
                    count(current) >= count(previous) + added,
                    "Inserir/copiar/colar quadros-chave deve alterar dados normais do clip",
                )
            }
            "card_one" | "card_two" | "card_three" | "card_four" => {
                let scene = self
                    .editor
                    .play
                    .runtime
                    .as_ref()
                    .ok_or("Runtime de carta ausente")?
                    .scene();
                let energy = scene.entities.iter().find_map(|entity| {
                    entity
                        .attributes
                        .get("Energia")
                        .and_then(oxy_core::document::Value::number)
                });
                let health = scene.entities.iter().find_map(|entity| {
                    entity
                        .attributes
                        .get("Vida")
                        .and_then(oxy_core::document::Value::number)
                });
                let expected = match label {
                    "card_one" => (2., 75.),
                    "card_two" => (1., 50.),
                    _ => (0., 25.),
                };
                ensure(
                    energy == Some(expected.0) && health == Some(expected.1),
                    &format!(
                        "Clique da carta: energia/vida {energy:?}/{health:?}, esperado {expected:?}"
                    ),
                )
            }
            "gizmo_moved" => {
                let entity = self
                    .editor
                    .scene()
                    .entity(self.created.as_deref().ok_or("Objeto de QA ausente")?)
                    .ok_or("Objeto removido")?;
                ensure(
                    entity.transform.position[0] > 0.1,
                    "Arrasto visual do eixo X deve mover o objeto",
                )
            }
            "gizmo_undo" => ensure(
                self.base.as_ref() == Some(&self.editor.state),
                "Undo deve restaurar o arrasto inteiro de transformação",
            ),
            "studio_isolated" => {
                let focus = self
                    .editor
                    .studio
                    .focus
                    .clone()
                    .ok_or("Estúdio sem objeto em foco")?;
                ensure(
                    self.editor.selected.as_ref() == Some(&focus),
                    "O Estúdio deve isolar o objeto selecionado",
                )?;
                let shown = self.editor.view_scene();
                let subtree = self.editor.studio_subtree();
                ensure(
                    shown
                        .entities
                        .iter()
                        .filter(|e| e.has_geometry())
                        .all(|e| subtree.contains(&e.id)),
                    "O Estúdio mostra objetos fora da peça isolada",
                )?;
                ensure(
                    shown.entities.len() < self.editor.scene().entities.len(),
                    "O Estúdio deve esconder o resto da cena",
                )?;
                ensure(
                    self.editor.studio.parked_camera.is_some(),
                    "A câmera da cena deve ficar guardada fora do Estúdio",
                )
            }
            "playing" => ensure(
                self.editor.showing_game()
                    && self.editor.play.capture
                    && self
                        .editor
                        .play
                        .runtime
                        .as_ref()
                        .is_some_and(|runtime| !runtime.paused),
                "Jogo deveria estar executando e capturando entrada",
            ),
            "game_moved" => {
                let runtime = self
                    .editor
                    .play
                    .runtime
                    .as_ref()
                    .ok_or("Runtime não iniciou")?;
                let original = self
                    .base
                    .as_ref()
                    .and_then(|base| base.project.scene(&self.editor.scene_id))
                    .and_then(|scene| {
                        scene.entities.iter().find(|entity| {
                            entity
                                .controller
                                .as_ref()
                                .is_some_and(|controller| controller.enabled)
                        })
                    })
                    .ok_or("Controlador da cena de validação ausente")?;
                let played = runtime
                    .scene()
                    .entity(&original.id)
                    .ok_or("Controlador removido")?;
                ensure(
                    played.transform.position[0] > original.transform.position[0] + 0.01,
                    "Entrada D remapeada deve mover o controlador no runtime",
                )
            }
            "left_game_paused" | "return_still_paused" | "escape_paused" => ensure(
                !self.editor.play.capture
                    && self
                        .editor
                        .play
                        .runtime
                        .as_ref()
                        .is_some_and(|runtime| runtime.paused && !runtime.game_paused())
                    && self.test_chip() == Some("Pausado"),
                "Jogo deveria pausar e liberar entrada; sem menu de pausa, Esc pausa o teste",
            ),
            "stop_isolated" => ensure(
                self.editor.play.runtime.is_none()
                    && self.base.as_ref() == Some(&self.editor.state),
                "Parar deve descartar runtime e preservar documento exato",
            ),
            "scene_3d" => ensure(
                self.editor.scene().kind == SceneKind::ThreeD,
                "Seletor de cena não abriu 3D",
            ),
            "paint_baseline" => {
                self.before_paint = Some(self.editor.state.clone());
                Ok(())
            }
            "paint_changed" => {
                ensure(
                    self.before_paint
                        .as_ref()
                        .is_some_and(|before| before.images != self.editor.state.images),
                    "Pincelada não mudou pixels reais",
                )?;
                self.after_paint = Some(self.editor.state.clone());
                Ok(())
            }
            "paint_undo" => ensure(
                self.before_paint.as_ref() == Some(&self.editor.state),
                "Undo deve desfazer o gesto inteiro",
            ),
            "paint_redo" => ensure(
                self.after_paint.as_ref() == Some(&self.editor.state),
                "Redo deve recuperar exatamente os pixels",
            ),
            "saved_roundtrip" => {
                let path = self
                    .editor
                    .path
                    .as_ref()
                    .ok_or("Arquivo de projeto ausente")?;
                let project = oxy_core::persistence::load_project(path)?;
                ensure(
                    project == self.editor.state.project,
                    "Salvar deve preservar os dados editados",
                )?;
                // Lazy residency is not document state. Only resident (including dirty) buffers
                // can be compared, and no missing CPU entry implies a missing PNG reference.
                for (id, image) in self.editor.state.images.iter() {
                    let asset = project.asset(id).ok_or("Textura sem referência estável")?;
                    let read = oxy_core::painting::PaintImage::load(
                        &path.parent().unwrap().join(&asset.path),
                    )?;
                    ensure(&read == image, "PNG reaberto diverge dos pixels em memória")?;
                }
                Ok(())
            }
            "dock_least" => {
                // The person dragged the dock to its least height on the Console: lower than two
                // of the Library's rows of 24 points under what it draws above them.
                let dock = self.surface.dock.ok_or("A doca não foi desenhada")?;
                let chrome = self
                    .editor
                    .qa_library_chrome()
                    .ok_or("A Biblioteca não mediu o que fica acima das linhas")?;
                ensure(
                    self.editor.dock_open()
                        && self.editor.dock.tab == crate::app::DockTab::Console
                        && dock.height() < chrome + 2. * 24.,
                    &format!(
                        "A doca deveria estar aberta no Console, mais baixa que duas linhas sob \
                         {chrome} pt: {}",
                        dock.height()
                    ),
                )
            }
            "dock_reveal_rows" => {
                // A reveal in the Library from there (Salvar hierarquia como modelo, in a project
                // of the old layout): the dock grows to keep two of the Library's rows of 24
                // points under the old layout's banner and the chips, the revealed model's row
                // with its action among them.
                let dock = self.surface.dock.ok_or("A doca não foi desenhada")?;
                ensure(
                    self.editor.dock_open() && self.editor.dock.tab == crate::app::DockTab::Library,
                    "A revelação não abriu a Biblioteca",
                )?;
                let banner = self
                    .surface
                    .texts
                    .iter()
                    .find(|t| {
                        t.text
                            .starts_with("Salve o projeto para organizar em pastas")
                            && dock.contains(t.rect.center())
                    })
                    .ok_or("A Biblioteca não mostra a faixa do formato antigo")?;
                let chrome = self
                    .editor
                    .qa_library_chrome()
                    .ok_or("A Biblioteca não mediu o que fica acima das linhas")?;
                let rows = dock.top() + chrome;
                ensure(
                    rows > banner.rect.bottom(),
                    "A medida do que fica acima das linhas deixou a faixa de fora",
                )?;
                ensure(
                    dock.height() + 0.5 >= chrome + 2. * 24.,
                    &format!(
                        "A doca ficou com {} pt, sem duas linhas sob {chrome} pt",
                        dock.height()
                    ),
                )?;
                let action = self
                    .surface
                    .texts
                    .iter()
                    .find(|t| t.text == "Colocar na cena")
                    .ok_or("A linha do modelo revelado não aparece")?;
                ensure(
                    action.rect.top() >= rows - 0.5 && action.rect.bottom() <= dock.bottom(),
                    "A ação do modelo revelado não ficou inteira entre as linhas",
                )
            }
            "old_layout_notice_gone" => {
                // What the first save of a project of the old layout does went away by itself,
                // as the timed notices do, uncovering the end of the dock; the Library's banner
                // and the Console still say it.
                let shows =
                    |start: &str| self.surface.texts.iter().any(|t| t.text.starts_with(start));
                ensure(
                    !shows("Este projeto está no formato antigo da OXY"),
                    "O aviso do formato antigo continua na tela",
                )?;
                ensure(
                    shows("Salve o projeto para organizar em pastas"),
                    "A Biblioteca não mostra a faixa do formato antigo",
                )?;
                ensure(
                    self.editor.console.messages.iter().any(|m| {
                        m.starts_with("Este projeto está no formato antigo da OXY. Ao salvar")
                    }),
                    "O Console não guardou o aviso do formato antigo",
                )
            }
            "old_layout_notice_stays" => ensure(
                // Why the project stays in the old layout waits to be dismissed.
                self.surface.texts.iter().any(|t| {
                    t.text
                        .starts_with("Este projeto está no formato antigo da OXY e continua nele")
                }),
                "O aviso de que o projeto continua no formato antigo sumiu sozinho",
            ),
            _ => self.check_spatial(label),
        }
    }

    fn step(&mut self, ctx: &egui::Context) -> Result<bool, String> {
        let Some(action) = self.actions.front().cloned() else {
            return Ok(true);
        };
        let description;
        match action {
            Action::BodyPatch(label) => {
                self.body_patch_input(label)?;
                description = format!("Entrada do patch: {label}");
            }
            Action::BodyDrag(axis, delta, cancel) => {
                self.body_patch_drag(axis, delta, cancel)?;
                description = "Arrastar posição física do corpo".into();
            }
            Action::BodyField(value) => {
                let rect = ctx
                    .data(|d| d.get_temp::<Rect>(egui::Id::new(("body_offset_field", "Y "))))
                    .ok_or("Campo Y do corpo ausente")?;
                self.click(rect.center());
                self.click(rect.center());
                self.key(Key::A, true);
                self.events.push_back(vec![Event::Text(value.into())]);
                self.key(Key::Enter, false);
                description = format!("Editar campo Y do corpo: {value}");
            }
            Action::ReopenProject => {
                let before = self.editor.state.project.clone();
                self.editor
                    .open(self.editor.path.clone().ok_or("Projeto sem arquivo")?);
                if self.editor.state.project != before {
                    return Err("Reabertura perdeu os dados editados".into());
                }
                description = "Reabrir projeto no editor e comparar todos os documentos".into();
            }
            Action::WheelZoom(delta) => {
                let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
                self.events
                    .push_back(vec![Event::PointerMoved(rect.center())]);
                self.events.push_back(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0., delta),
                    modifiers: Modifiers::NONE,
                }]);
                description = format!("Zoom pela roda do mouse: {delta}");
            }
            Action::PanZoom => {
                let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
                self.drag(rect.center(), rect.center() + Vec2::new(27., -18.));
                for events in &mut self.events {
                    for event in events {
                        if let Event::PointerButton { button, .. } = event {
                            *button = PointerButton::Middle;
                        }
                    }
                }
                self.events.push_back(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0., 90.),
                    modifiers: Modifiers::NONE,
                }]);
                description = "Pan e zoom reais no viewport".into();
            }
            Action::DragHold(from, to) => {
                let source = self
                    .editor
                    .qa_icon_rect(from)
                    .ok_or_else(|| format!("Origem do arrasto ausente: {from}"))?
                    .center();
                let target = self
                    .editor
                    .qa_icon_rect(to)
                    .map(|rect| rect.center())
                    .or_else(|| self.find(to, false))
                    .ok_or_else(|| format!("Destino do arrasto ausente: {to}"))?;
                self.drag_hold(source, target);
                description = format!("Arrastar e segurar: {from} → {to}");
            }
            Action::DragHoldWorld(from, world) => {
                let source = self
                    .editor
                    .qa_icon_rect(from)
                    .ok_or_else(|| format!("Origem do arrasto ausente: {from}"))?
                    .center();
                let target = self.world_position(world)?;
                self.drag_hold(source, target);
                description = format!("Arrastar e segurar: {from} → {world:?} na cena");
            }
            Action::HoverFile(file, to) => {
                let target = self
                    .editor
                    .qa_icon_rect(to)
                    .map(|rect| rect.center())
                    .or_else(|| self.find(to, false))
                    .ok_or_else(|| format!("Destino do arquivo ausente: {to}"))?;
                self.hover_file(file, target)?;
                description = format!("Arquivo de fora sobre a janela: {file} → {to}");
            }
            Action::HoverFileWorld(file, world) => {
                let target = self.world_position(world)?;
                self.hover_file(file, target)?;
                description = format!("Arquivo de fora sobre a janela: {file} → {world:?} na cena");
            }
            Action::DropFile => {
                let file = self
                    .hovered_file
                    .take()
                    .ok_or("Nenhum arquivo de fora sobre a janela")?;
                self.dropped_file = Some(file);
                description = "Soltar o arquivo de fora".into();
            }
            Action::Clipboard { clip, shift } => {
                let modifiers = Modifiers {
                    ctrl: true,
                    command: true,
                    shift,
                    ..Modifiers::NONE
                };
                // The release of the letter carries the keys held, as winit tells egui; it
                // presses nothing. The second one lets the letter go, for the next press.
                let (key, event, name) = match clip {
                    ClipKey::Copy => (Key::C, Event::Copy, "Copiar"),
                    ClipKey::Cut => (Key::X, Event::Cut, "Cortar"),
                    // The editor reads none of the text: any one tells it to paste.
                    ClipKey::Paste => {
                        let text = "Quadros da OXY Engine".into();
                        (Key::V, Event::Paste(text), "Colar")
                    }
                };
                let release = Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: false,
                    repeat: false,
                    modifiers,
                };
                self.events.push_back(vec![release.clone(), event]);
                self.events.push_back(vec![release]);
                self.events.push_back(vec![]);
                description = format!(
                    "{name} {}pela área de transferência",
                    if shift { "a pose " } else { "" }
                );
            }
            Action::LaneDrag(from, at, to, until) => {
                let start = self
                    .editor
                    .qa_icon_rect(from)
                    .ok_or_else(|| format!("Trilha ausente: {from}"))?;
                let end = self
                    .editor
                    .qa_icon_rect(to)
                    .ok_or_else(|| format!("Trilha ausente: {to}"))?;
                let point = |rect: Rect, fraction: f32| {
                    Pos2::new(rect.left() + rect.width() * fraction, rect.center().y)
                };
                self.drag(point(start, at), point(end, until));
                description = format!("Caixa na linha do tempo: {from} {at} → {to} {until}");
            }
            Action::DragToLane(control, lane, fraction) => {
                let from = self
                    .editor
                    .qa_icon_rect(control)
                    .ok_or_else(|| format!("Controle registrado não encontrado: {control}"))?
                    .center();
                let lane_rect = self
                    .editor
                    .qa_icon_rect(lane)
                    .ok_or_else(|| format!("Trilha ausente: {lane}"))?;
                let to = Pos2::new(lane_rect.left() + lane_rect.width() * fraction, from.y);
                self.drag(from, to);
                description = format!("Arrastar {control} até {fraction} de {lane}");
            }
            Action::TypeInto(control, text) => {
                let point = self
                    .editor
                    .qa_icon_rect(control)
                    .ok_or_else(|| format!("Controle registrado não encontrado: {control}"))?
                    .center();
                self.click(point);
                self.click(point);
                self.key(Key::A, true);
                self.events.push_back(vec![Event::Text(text.into())]);
                self.key(Key::Enter, false);
                description = format!("Digitar {text} em {control}");
            }
            Action::WheelOver(control, delta, modifiers) => {
                let point = self
                    .editor
                    .qa_icon_rect(control)
                    .ok_or_else(|| format!("Controle registrado não encontrado: {control}"))?
                    .center();
                self.events.push_back(vec![Event::PointerMoved(point)]);
                self.events.push_back(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0., delta),
                    modifiers,
                }]);
                self.events.push_back(vec![]);
                description = format!("Roda sobre {control}: {delta} com {modifiers:?}");
            }
            Action::WheelHold(steps) => {
                self.events.push_back(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: Vec2::new(0., steps),
                    modifiers: Modifiers::NONE,
                }]);
                self.events.push_back(vec![]);
                description = format!("Roda do mouse por {steps} passos, sem mover o ponteiro");
            }
            Action::GizmoBy { local, by, hold } => {
                let from = self
                    .surface
                    .gizmo_x
                    .ok_or("Controle visual vermelho do eixo X não encontrado")?;
                let to = std::array::from_fn(|i| local[i] + by[i]);
                let delta = self.component_point(to)? - self.component_point(local)?;
                self.drag(from, from + delta);
                if hold {
                    self.events.pop_back();
                }
                description = format!(
                    "Arrastar o eixo X por {by:?} m{}",
                    if hold { " e segurar" } else { "" }
                );
            }
            Action::PlaneClick(at, modifiers, double) => {
                let point = self.plane_position(at)?;
                self.events.push_back(vec![Event::PointerMoved(point)]);
                for _ in 0..=usize::from(double) {
                    for pressed in [true, false] {
                        self.events.push_back(vec![Event::PointerButton {
                            pos: point,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers,
                        }]);
                    }
                }
                self.events.push_back(vec![]);
                description = format!(
                    "{} no plano da curva em {at:?}, com {modifiers:?}",
                    if double { "Duplo clique" } else { "Clique" }
                );
            }
            Action::PlaneDrag(from, to) => {
                let (start, end) = (self.plane_position(from)?, self.plane_position(to)?);
                self.drag(start, end);
                self.events.push_back(vec![]);
                description = format!("Arrastar no plano da curva de {from:?} até {to:?}");
            }
            Action::LineClick(segment, modifiers) => {
                let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
                let curve = self
                    .editor
                    .qa_curve(rect)
                    .ok_or("Nenhuma curva em desenho")?;
                let n = curve.outline.len();
                let (a, b) = (
                    *curve.outline.get(segment).ok_or("Trecho fora da linha")?,
                    curve.outline[(segment + 1) % n],
                );
                let middle = (a + b) * 0.5;
                let point = self.plane_position(middle.to_array())?;
                self.click_with(point, PointerButton::Primary, modifiers);
                description =
                    format!("Clique no meio do trecho {segment} da linha, com {modifiers:?}");
            }
            Action::TabDrag(metres) => {
                let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
                let curve = self
                    .editor
                    .qa_curve(rect)
                    .ok_or("Nenhuma curva em desenho")?;
                let tab = curve.tab.ok_or("A alça da linha não foi desenhada")?;
                let delta = self.plane_position([metres, 0.])? - self.plane_position([0., 0.])?;
                self.drag(tab.center(), tab.center() + delta);
                self.events.push_back(vec![]);
                description = format!("Arrastar a alça da linha por {metres} m");
            }
            Action::Release => {
                let at = ctx
                    .input(|i| i.pointer.latest_pos())
                    .ok_or("Nenhum arrasto segurado")?;
                self.events.push_back(vec![Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: std::mem::take(&mut self.held_modifiers),
                }]);
                description = "Soltar o arrasto".into();
            }
            Action::CollapseEntity(label) => {
                self.entity_position(label)
                    .ok_or("Grupo fora da hierarquia")?;
                let button = self
                    .editor
                    .qa_icon_rect(&format!("Recolher {label}"))
                    .or_else(|| self.editor.qa_icon_rect(&format!("Expandir {label}")))
                    .ok_or("Controle de expansão ausente")?
                    .center();
                self.click(button);
                description = format!("Recolher/expandir {label}");
            }
            Action::CameraDrag(field, delta, cancel) => {
                self.camera_drag(field, delta, cancel)?;
                description = format!("Arrastar alça de câmera {field:?} por {delta} m");
            }
            Action::MeasureCamera(label) => {
                self.camera_measurement = Some(camera_authoring::Measurement {
                    label,
                    samples: vec![],
                    warm: 20,
                    draws_after_warmup: None,
                });
                self.wait = 125;
                description = format!("Medir CPU do host: {label}");
            }
            Action::SpatialDrag {
                face,
                delta,
                cancel,
            } => {
                let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
                let id = self.editor.selected.as_deref().ok_or("Seleção ausente")?;
                let scene = self.editor.scene();
                let pivot = self.editor.spatial.mode == crate::app::Tool::Pivot;
                let from = if pivot {
                    scene.world_matrix(id)?.transform_point3(glam::Vec3::from(
                        scene.entity(id).unwrap().transform.pivot,
                    ))
                } else {
                    let b = oxy_core::spatial::collider_bounds(scene, id)?;
                    let mut p = (b.min + b.max) * 0.5;
                    if let Some(face) = face {
                        let axis = face / 2;
                        p[axis] = if face % 2 == 0 {
                            b.min[axis]
                        } else {
                            b.max[axis]
                        };
                    }
                    p
                };
                let start = oxy_render::collider_debug::project(&self.editor.camera, rect, from)
                    .ok_or("Alça fora da câmera")?;
                let end = oxy_render::collider_debug::project(
                    &self.editor.camera,
                    rect,
                    from + glam::Vec3::from(delta),
                )
                .ok_or("Destino fora da câmera")?;
                self.base = Some(self.editor.state.clone());
                self.drag(start, end);
                if cancel {
                    let release = self.events.pop_back().unwrap();
                    self.key(Key::Escape, false);
                    self.events.push_back(release);
                }
                description = "Arrastar alça espacial por projeção da câmera".into();
            }
            Action::Spatial3D => {
                self.setup_spatial_3d()?;
                description = "Abrir montagem 3D transformada de validação".into();
            }
            Action::InterfaceScale(scale) => {
                self.editor.scale = scale;
                description = format!("Escala de interface {scale}");
            }
            Action::SelectEntity(label)
            | Action::ControlSelect(label)
            | Action::DoubleEntity(label) => {
                let position = self
                    .entity_position(label)
                    .ok_or_else(|| format!("Objeto da hierarquia não encontrado: {label}"))?;
                if matches!(action, Action::ControlSelect(_)) {
                    self.click_with(
                        position,
                        PointerButton::Primary,
                        Modifiers {
                            ctrl: true,
                            command: true,
                            ..Modifiers::NONE
                        },
                    );
                } else {
                    self.click(position);
                    if matches!(action, Action::DoubleEntity(_)) {
                        self.click(position);
                    }
                }
                description = format!("Selecionar hierarquia: {label}");
            }
            Action::Context(label) | Action::ContextEntity(label) => {
                let point = if matches!(action, Action::ContextEntity(_)) {
                    self.entity_position(label)
                } else {
                    self.find(label, false)
                }
                .ok_or_else(|| format!("Alvo de menu de contexto ausente: {label}"))?;
                self.click_with(point, PointerButton::Secondary, Modifiers::NONE);
                description = format!("Abrir menu de contexto: {label}");
            }
            Action::Reparent(from, to) => {
                let source = self
                    .entity_position(from)
                    .ok_or_else(|| format!("Origem de DnD ausente: {from}"))?;
                let target = self
                    .entity_position(to)
                    .or_else(|| self.find(to, false))
                    .ok_or_else(|| format!("Destino de DnD ausente: {to}"))?;
                self.drag(source, target);
                description = format!("Arrastar hierarquia: {from} → {to}");
            }
            Action::EditValue(label, value) => {
                let anchor = self
                    .find(label, false)
                    .ok_or_else(|| format!("Rótulo do campo ausente: {label}"))?;
                let point = self
                    .surface
                    .texts
                    .iter()
                    .skip(
                        self.surface
                            .texts
                            .iter()
                            .rposition(|text| text.text == label)
                            .map_or(0, |index| index + 1),
                    )
                    .filter(|text| {
                        let p = text.rect.center();
                        p.x > anchor.x && (p.y - anchor.y).abs() < 8.
                    })
                    .min_by(|a, b| a.rect.left().total_cmp(&b.rect.left()))
                    .map(|text| text.rect.center())
                    .ok_or_else(|| format!("Valor editável após {label} ausente"))?;
                self.click(point);
                self.click(point);
                self.key(Key::A, true);
                self.events.push_back(vec![Event::Text(value.into())]);
                self.key(Key::Enter, false);
                description = format!("Editar campo visível: {label} = {value}");
            }
            Action::Scroll(label, delta) | Action::ScrollAt(label, delta) => {
                let anchor = self
                    .find(label, false)
                    .ok_or_else(|| format!("Área para rolagem não encontrada: {label}"))?;
                self.events.push_back(vec![Event::PointerMoved(
                    anchor
                        + if matches!(action, Action::ScrollAt(..)) {
                            Vec2::ZERO
                        } else {
                            Vec2::new(0., 110.)
                        },
                )]);
                self.events.push_back(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0., delta),
                    modifiers: Modifiers::NONE,
                }]);
                description = format!("Rolar painel {label}");
            }
            Action::DeleteTextureAsset => {
                let id = self
                    .editor
                    .selected
                    .as_deref()
                    .and_then(|id| self.editor.scene().entity(id))
                    .and_then(|entity| entity.material.texture.as_deref())
                    .ok_or("Textura selecionada ausente")?;
                let asset = self
                    .editor
                    .state
                    .project
                    .asset(id)
                    .ok_or("Recurso selecionado ausente")?;
                self.find("Biblioteca", false)
                    .ok_or("Biblioteca não visível")?;
                let row = self
                    .editor
                    .qa_icon_rect(&format!("Recurso: {}", asset.name))
                    .ok_or("Localizar na biblioteca não revelou o recurso")?;
                // The row's menu; the next action clicks its Excluir….
                self.click_with(row.center(), PointerButton::Secondary, Modifiers::NONE);
                description = "Abrir o menu da linha da própria textura na Biblioteca".into();
            }
            Action::Click(label) | Action::OptionalClick(label) => {
                let Some(position) = self.find(label, false) else {
                    if matches!(action, Action::OptionalClick(_)) {
                        self.actions.pop_front();
                        return Ok(false);
                    }
                    self.missing += 1;
                    if self.missing < 70 {
                        return Ok(false);
                    }
                    return Err(format!("Controle visível não encontrado: {label}"));
                };
                // Modal areas animate into their measured size using wall time, not frame count.
                // Wait for a stable visible target rather than clicking stale intermediate pixels.
                if self
                    .click_candidate
                    .is_none_or(|(text, p, _)| text != label || p.distance(position) > 0.25)
                {
                    self.click_candidate = Some((label, position, Instant::now()));
                    return Ok(false);
                }
                if self.click_candidate.unwrap().2.elapsed() < Duration::from_millis(100) {
                    return Ok(false);
                }
                self.click_candidate = None;
                self.click(position);
                let menu = if egui::Popup::is_any_open(ctx) {
                    " com menu aberto"
                } else {
                    ""
                };
                description = format!("Clique: {label} em {position:?}{menu}");
            }
            Action::ClickLeftmost(label) => {
                let Some(position) = self
                    .surface
                    .texts
                    .iter()
                    .filter(|target| target.text == label)
                    .min_by(|a, b| a.rect.left().total_cmp(&b.rect.left()))
                    .map(|target| target.rect.center())
                else {
                    return Err(format!("Controle visível não encontrado: {label}"));
                };
                self.click(position);
                description = format!("Clique: {label} em {position:?}, o mais à esquerda");
            }
            Action::Text(text) => {
                self.events.push_back(vec![Event::Text(text.into())]);
                description = format!("Digitar: {text}");
            }
            Action::Key(key, control) => {
                self.key(key, control);
                description = format!("Tecla {key:?}, Ctrl={control}");
            }
            Action::HoldSeconds(key, seconds) => {
                self.events.push_back(vec![Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
                self.held_until = Some((key, Instant::now() + Duration::from_secs_f32(seconds)));
                description = format!("Entrada real {key:?} durante {seconds}s de simulação");
            }
            Action::RelativeLook(delta) => {
                self.events.push_back(vec![Event::MouseMoved(delta)]);
                description = format!("Deslocamento relativo no RawInput: {delta:?}");
            }
            Action::Hold(key, frames) => {
                self.events.push_back(vec![Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
                for _ in 0..frames {
                    self.events.push_back(vec![]);
                }
                self.events.push_back(vec![Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
                description = format!("Manter {key:?} por {frames} quadros");
            }
            Action::Wait(frames) => {
                self.wait = frames;
                description = format!("Reproduzir {frames} quadros sem entrada");
            }
            Action::WaitSeconds(seconds) => {
                self.rest_until = Some(Instant::now() + Duration::from_secs_f32(seconds));
                description = format!("Esperar {seconds} s de relógio sem entrada");
            }
            Action::DockHeight(height) => {
                if !self.editor.dock_open() {
                    return Err("A doca está recolhida".into());
                }
                let id = egui::Id::new("dock");
                let mut state = egui::containers::panel::PanelState::load(ctx, id)
                    .ok_or("A doca aberta não foi desenhada")?;
                state.rect.min.y = state.rect.max.y - height;
                ctx.data_mut(|data| data.insert_persisted(id, state));
                self.wait = 4;
                description = format!("Arrastar a borda da doca até {height} pt de altura");
            }
            Action::Card => {
                let position = self
                    .surface
                    .texts
                    .iter()
                    .find(|text| text.text.contains("Clique para jogar"))
                    .map(|text| text.rect.center())
                    .ok_or("Texto do botão da carta não encontrado")?;
                self.click(position);
                description = "Clique real no botão da carta".into();
            }
            Action::Resize(size) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                self.wait = 20;
                description = format!("Redimensionar: {size:?}");
            }
            Action::Screenshot(name) => {
                let (_, start) = self.shot_wait.get_or_insert((name, Instant::now()));
                if start.elapsed() < Duration::from_millis(180) {
                    return Ok(false);
                }
                self.shot_wait = None;
                self.pending_shot = Some(name.into());
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    name.to_owned(),
                )));
                description = format!("Captura GPU da janela: {name}");
            }
            Action::ResizePhysical(size) => {
                let logical_size = size / ctx.pixels_per_point();
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(logical_size));
                ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(logical_size));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(logical_size));
                // The OS applies the size asynchronously: wait for it, not for a frame count.
                self.resize = Some((size, Instant::now() + Duration::from_secs(10)));
                self.wait = 3;
                description = format!("Janela: {} × {} pixels físicos", size.x, size.y);
            }
            Action::Check(label) => {
                self.check(label)?;
                description = format!("Verificado: {label}");
            }
            Action::Final(label) => {
                self.final_action(ctx, label)?;
                description = format!("Fluxo integrado: {label}");
            }
            Action::Direct(label) => {
                self.direct_action(label)?;
                description = format!("Edição direta: {label}");
            }
            Action::DirectDrag { pixels, cancel } => {
                let from = self
                    .surface
                    .direct_handle
                    .ok_or("Alça da operação não foi desenhada")?;
                let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
                let id = self.editor.selected.as_ref().ok_or("Peça ausente")?;
                let e = self.editor.scene().entity(id).unwrap();
                let mesh = e.mesh.as_ref().map_or_else(
                    || oxy_core::geometry::primitives::for_entity(e),
                    |m| Ok(m.clone()),
                )?;
                let vertices = self.editor.mesh_components().vertices(&mesh);
                let center = vertices
                    .iter()
                    .filter_map(|id| mesh.position(*id))
                    .sum::<glam::Vec3>()
                    / vertices.len().max(1) as f32;
                let world = self.editor.scene().world_matrix(id)?;
                let origin = oxy_render::collider_debug::project(
                    &self.editor.camera,
                    rect,
                    world.transform_point3(center),
                )
                .ok_or("Centro não projetado")?;
                let to = from + (from - origin).normalized() * pixels;
                self.drag(from, to);
                if cancel {
                    let release = self.events.pop_back().unwrap();
                    self.events.push_back(vec![Event::Key {
                        key: Key::Escape,
                        physical_key: Some(Key::Escape),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::ALT | Modifiers::SHIFT,
                    }]);
                    self.events.push_back(release);
                    self.events.push_back(vec![Event::Key {
                        key: Key::Escape,
                        physical_key: Some(Key::Escape),
                        pressed: false,
                        repeat: false,
                        modifiers: Modifiers::ALT | Modifiers::SHIFT,
                    }]);
                }
                description = "Arrasto real pela alça da operação, sem confirmação extra".into();
            }
            Action::SelectNode(label) => {
                let point = self.find(label, true).ok_or("Nó não visível no grafo")?;
                self.click(point);
                description = format!("Selecionar nó: {label}");
            }
            Action::DragNode(label) => {
                let from = self
                    .find(label, true)
                    .ok_or("Título do nó não está visível no canvas")?;
                self.drag(from, from + Vec2::new(200., 140.));
                description = "Arrastar nó pelo título".into();
            }
            Action::ConnectPorts => {
                let mut ports = self.surface.ports.clone();
                ports.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
                if ports.len() != 3 {
                    return Err(format!(
                        "Esperadas 3 portas de execução visíveis; encontradas {}",
                        ports.len()
                    ));
                }
                self.click(ports[0]);
                self.click(ports[1]);
                description = "Conectar saída e entrada pelas portas visuais".into();
            }
            Action::PaintFace { new, image } => {
                let (old_face, new_face) = self.paint_faces.ok_or("Faces de teste ausentes")?;
                let mesh = self.editor.model_source()?;
                let face = mesh
                    .face(if new { new_face } else { old_face })
                    .ok_or("Face ausente")?;
                let p = if image {
                    let uv = face
                        .corners
                        .iter()
                        .map(|c| glam::Vec2::from(c.uv))
                        .sum::<glam::Vec2>()
                        / face.corners.len() as f32;
                    let rect = self.surface.png.ok_or("Imagem ausente")?;
                    rect.min + Vec2::new(uv.x, uv.y) * rect.size()
                } else {
                    let local = face
                        .corners
                        .iter()
                        .map(|c| mesh.position(c.vertex).unwrap())
                        .sum::<glam::Vec3>()
                        / face.corners.len() as f32;
                    let world = self
                        .editor
                        .scene()
                        .world_matrix(self.editor.selected.as_deref().ok_or("Seleção ausente")?)?;
                    oxy_render::collider_debug::project(
                        &self.editor.camera,
                        self.surface.native_viewport.ok_or("Viewport ausente")?,
                        world.transform_point3(local),
                    )
                    .ok_or("Face fora da projeção")?
                };
                self.click(p);
                description = format!(
                    "Clique real na face {} pela {}",
                    if new { "nova" } else { "antiga" },
                    if image { "imagem" } else { "peça" }
                );
            }
            Action::Paint => {
                let rect = self
                    .surface
                    .png
                    .ok_or("Prévia PNG pintável não encontrada")?;
                self.drag(rect.min + rect.size() * 0.33, rect.min + rect.size() * 0.63);
                description = "Pincelada real no PNG".into();
            }
            Action::ImageClick(uv, modifiers) => {
                let rect = self
                    .surface
                    .png
                    .ok_or("Prévia PNG pintável não encontrada")?;
                let point = rect.min + Vec2::from(uv) * rect.size();
                self.click_with(point, PointerButton::Primary, modifiers);
                description = format!("Clique no PNG em {uv:?}, com {modifiers:?}");
            }
            Action::CanvasClick(at) => {
                let area = self
                    .editor
                    .qa_icon_rect("Imagem da textura")
                    .ok_or("Painel da textura ausente")?;
                self.click(area.min + Vec2::from(at) * area.size());
                description = format!("Clique no painel da textura em {at:?}");
            }
            Action::ImageDrag(from, to) => {
                let rect = self.surface.png.ok_or("Imagem da textura não encontrada")?;
                let at = |uv: [f32; 2]| rect.min + Vec2::from(uv) * rect.size();
                self.drag(at(from), at(to));
                description = format!("Arrasto na imagem da textura de {from:?} até {to:?}");
            }
            Action::ImageHold(from, to, modifiers) => {
                let rect = self.surface.png.ok_or("Imagem da textura não encontrada")?;
                let at = |uv: [f32; 2]| rect.min + Vec2::from(uv) * rect.size();
                self.drag(at(from), at(to));
                // Without the release, which comes with `Release`.
                self.events.pop_back();
                self.held_modifiers = modifiers;
                description = format!(
                    "Arrasto segurado na imagem da textura de {from:?} até {to:?}, com {modifiers:?}"
                );
            }
            Action::PieceClick(modifiers) => {
                let at = self.component_point([0.; 3])?;
                self.click_with(at, PointerButton::Primary, modifiers);
                description = format!("Clique no meio da peça, com {modifiers:?}");
            }
            Action::PieceHold(by) => {
                let at = self.component_point([0.; 3])?;
                self.drag(at, at + Vec2::from(by));
                // Without the release, which comes with `Release`.
                self.events.pop_back();
                description = format!("Arrasto segurado na peça por {by:?} pontos");
            }
            Action::ControlDrag(label, by) => {
                let rect = self.surface.png.ok_or("Imagem da textura não encontrada")?;
                let from = self
                    .editor
                    .qa_icon_rect(label)
                    .ok_or_else(|| format!("Controle registrado não encontrado: {label}"))?
                    .center();
                self.drag(from, from + Vec2::from(by) * rect.size());
                description = format!("Arrasto do controle {label} por {by:?} da imagem");
            }
            Action::UvTurn(degrees) => {
                let rect = self.surface.png.ok_or("Imagem da textura não encontrada")?;
                let handle = self
                    .editor
                    .qa_icon_rect("Alça UV: girar")
                    .ok_or("A alça de girar não foi desenhada")?
                    .center();
                let uv = self.editor.qa_uv()?;
                let [left, top, right, bottom] = uv.bounds.ok_or("Nada selecionado no UV")?;
                let middle = Vec2::new(
                    (left + right) * 0.5 / uv.size[0] as f32,
                    (top + bottom) * 0.5 / uv.size[1] as f32,
                );
                let center = rect.min + middle * rect.size();
                // With y down, this turns the handle clockwise around the middle of the box.
                let (sin, cos) = degrees.to_radians().sin_cos();
                let from = handle - center;
                let turned = Vec2::new(from.x * cos - from.y * sin, from.x * sin + from.y * cos);
                self.drag(handle, center + turned);
                description = format!("Girar a seleção do UV em {degrees}° pela alça redonda");
            }
            Action::GizmoZ => {
                let from = self.surface.gizmo_z.ok_or("Controle Z não encontrado")?;
                self.drag(from, from + Vec2::new(50., -50.));
                description = "Girar braço pelo eixo Z".into();
            }
            Action::GizmoUniform => {
                let from = self
                    .surface
                    .gizmo_uniform
                    .ok_or("Alça central de escala ausente")?;
                self.drag(from, from + Vec2::new(70., -40.));
                description = "Escalar seleção pela alça central uniforme".into();
            }
            Action::ComponentClick(local, toggle) => {
                let point = self.component_point(local)?;
                let modifiers = if toggle {
                    Modifiers::CTRL
                } else {
                    Modifiers::NONE
                };
                self.events.push_back(vec![Event::PointerMoved(point)]);
                for pressed in [true, false] {
                    self.events.push_back(vec![Event::PointerButton {
                        pos: point,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers,
                    }]);
                }
                description = "Selecionar componente pelo ponto projetado na janela".into();
            }
            Action::ComponentGesture(local, modifiers, double) => {
                let point = self.component_point(local)?;
                self.events.push_back(vec![Event::PointerMoved(point)]);
                for _ in 0..=usize::from(double) {
                    for pressed in [true, false] {
                        self.events.push_back(vec![Event::PointerButton {
                            pos: point,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers,
                        }]);
                    }
                }
                description = format!(
                    "{} no componente pelo ponto projetado, com {modifiers:?}",
                    if double { "Duplo clique" } else { "Clique" }
                );
            }
            Action::ClickControl(label) => {
                let position = self
                    .editor
                    .qa_icon_rect(label)
                    .ok_or_else(|| format!("Controle registrado não encontrado: {label}"))?
                    .center();
                self.click(position);
                description = format!("Clique no controle {label} em {position:?}");
            }
            Action::ClickAt(label, across) => {
                let rect = self
                    .editor
                    .qa_icon_rect(label)
                    .ok_or_else(|| format!("Controle registrado não encontrado: {label}"))?;
                let position = egui::pos2(rect.left() + across * rect.width(), rect.center().y);
                self.click(position);
                description = format!("Clique no controle {label} a {across} da largura");
            }
            Action::ClickControlWith(label, modifiers, clicks) => {
                let position = self
                    .editor
                    .qa_icon_rect(label)
                    .ok_or_else(|| format!("Controle registrado não encontrado: {label}"))?
                    .center();
                for _ in 0..clicks {
                    self.click_with(position, PointerButton::Primary, modifiers);
                }
                description = format!("{clicks} clique(s) no controle {label} com {modifiers:?}");
            }
            Action::WorldClick(world) => {
                let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
                let p = oxy_render::collider_debug::project(
                    &self.editor.camera,
                    rect,
                    glam::Vec3::from(world),
                )
                .filter(|p| rect.contains(*p))
                .ok_or("Ponto fora do viewport")?;
                self.click(p);
                description = "Escolher ponto do mundo pelo mouse no viewport".into();
            }
            Action::ComponentBox => {
                let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
                self.drag(rect.min + Vec2::splat(14.), rect.max - Vec2::splat(14.));
                description = "Selecionar componentes com uma caixa no viewport".into();
            }
            Action::Chord(key, modifiers) => {
                for pressed in [true, false] {
                    self.events.push_back(vec![Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed,
                        repeat: false,
                        modifiers,
                    }]);
                }
                description = format!("Atalho {key:?} com {modifiers:?}");
            }
            Action::GizmoHold(delta) => {
                let from = self
                    .surface
                    .gizmo_x
                    .ok_or("Controle visual vermelho do eixo X não encontrado")?;
                self.drag(from, from + Vec2::new(delta, 0.));
                self.events.pop_back();
                description = "Segurar o eixo X".into();
            }
            Action::GizmoX | Action::GizmoDelta(_) | Action::GizmoCancel(_) => {
                let from = self
                    .surface
                    .gizmo_x
                    .ok_or("Controle visual vermelho do eixo X não encontrado")?;
                let delta = if let Action::GizmoDelta(delta) | Action::GizmoCancel(delta) = action {
                    delta
                } else {
                    75.
                };
                self.drag(from, from + Vec2::new(delta, 0.));
                if matches!(action, Action::GizmoCancel(_)) {
                    let release = self.events.pop_back().unwrap();
                    self.events.push_back(vec![Event::Key {
                        key: Key::Escape,
                        physical_key: Some(Key::Escape),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::ALT | Modifiers::SHIFT,
                    }]);
                    self.events.push_back(release);
                    self.events.push_back(vec![Event::Key {
                        key: Key::Escape,
                        physical_key: Some(Key::Escape),
                        pressed: false,
                        repeat: false,
                        modifiers: Modifiers::ALT | Modifiers::SHIFT,
                    }]);
                }
                description = "Arrastar eixo X pelo controle visual".into();
            }
            Action::Idle => {
                self.idle = Some(IdleProbe {
                    deadline: Instant::now() + Duration::from_millis(300),
                    measuring: false,
                    frames: 0,
                });
                wake_after(ctx, Duration::from_millis(300));
                description =
                    "Medir repouso sem request_repaint do harness (300 ms estabilização + 500 ms)"
                        .into();
            }
        }
        self.report.lock().unwrap().steps.push(description);
        self.actions.pop_front();
        self.missing = 0;
        self.wait = self.wait.max(5);
        Ok(false)
    }
}

impl eframe::App for NativeQa {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        // Preserve native screenshot responses; discard external input so other apps are untouched.
        input
            .events
            .retain(|event| matches!(event, Event::Screenshot { .. }));
        let scripted = self.events.pop_front().unwrap_or_default();
        input.modifiers = scripted
            .iter()
            .find_map(|event| {
                if let Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } = event
                {
                    Some(*modifiers)
                } else {
                    None
                }
            })
            .unwrap_or(self.held_modifiers);
        input.events.extend(scripted);
        // As winit tells a change of focus: egui lets go of the keys it held.
        if self.told_focused == self.unfocused {
            self.told_focused = !self.unfocused;
            input.events.push(Event::WindowFocused(self.told_focused));
        }
        input.focused = !self.unfocused;
        input.hovered_files.clear();
        input.dropped_files.clear();
        // The flow's own file from another program, as winit tells it: hovering, then dropped.
        if let Some(file) = &self.hovered_file {
            input.hovered_files.push(egui::HoveredFile {
                path: Some(file.clone()),
                ..Default::default()
            });
        }
        if let Some(file) = self.dropped_file.take() {
            input.dropped_files.push(egui::DroppedFile {
                path: Some(file),
                ..Default::default()
            });
        }
        if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            viewport.focused = Some(!self.unfocused);
        }
        self.editor.raw_input_hook(_ctx, input);
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.finished {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.start.elapsed() > Duration::from_secs(100) {
            self.fail(ctx, "QA nativo excedeu 100 segundos".into());
            return;
        }
        let screenshots = ctx.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| {
                    if let Event::Screenshot {
                        user_data, image, ..
                    } = event
                    {
                        user_data
                            .data
                            .as_ref()
                            .and_then(|data| data.downcast_ref::<String>())
                            .map(|name| (name.clone(), image.clone()))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        });
        for (name, pixels) in screenshots {
            self.report.lock().unwrap().steps.push(format!(
                "Captura {name}: {} × {} pixels físicos; {} pixels por ponto",
                pixels.width(),
                pixels.height(),
                ctx.pixels_per_point()
            ));
            let layout_name = name.strip_prefix("names-").unwrap_or(&name);
            let expected_layout =
                if layout_name.ends_with("-model.png") || layout_name.ends_with("-paint.png") {
                    if layout_name.starts_with("1440-") {
                        Some((1440, 900))
                    } else if layout_name.starts_with("920-") {
                        Some((920, 600))
                    } else {
                        None
                    }
                } else {
                    None
                };
            if let Some((width, height)) = expected_layout
                && (pixels.width() != width || pixels.height() != height)
            {
                self.fail(
                    ctx,
                    format!(
                        "Captura {name}: janela {} × {}, esperada {width} × {height}",
                        pixels.width(),
                        pixels.height()
                    ),
                );
                return;
            }
            if name == "920-scale160.png" && (pixels.width() != 920 || pixels.height() != 600) {
                self.fail(
                    ctx,
                    format!(
                        "Janela física incorreta: {} × {}",
                        pixels.width(),
                        pixels.height()
                    ),
                );
                return;
            }
            let rgba: Vec<u8> = pixels
                .pixels
                .iter()
                .flat_map(|pixel| pixel.to_array())
                .collect();
            let path = self.output.join(&name);
            if let Err(error) = image::save_buffer(
                &path,
                &rgba,
                pixels.width() as u32,
                pixels.height() as u32,
                image::ColorType::Rgba8,
            ) {
                self.fail(ctx, error.to_string());
                return;
            }
            self.report.lock().unwrap().screenshots.push(name);
            self.pending_shot = None;
        }
        let camera_start = Instant::now();
        self.editor.update(ctx, frame);
        self.camera_measurement_frame(camera_start.elapsed().as_secs_f64() * 1000.);
        self.surface = capture_surface(ctx);
        self.cursor_captured = oxy_render::input::cursor_captured(ctx);
        if let Some((key, deadline)) = self.held_until {
            if Instant::now() < deadline {
                ctx.request_repaint();
                return;
            }
            self.events.push_back(vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            self.held_until = None;
        }
        if let Some(deadline) = self.rest_until {
            if Instant::now() < deadline {
                ctx.request_repaint();
                return;
            }
            self.rest_until = None;
        }
        if let Some(idle) = &mut self.idle {
            if Instant::now() < idle.deadline {
                // Real input (the pointer over the window, focus changes) is not a repaint
                // the editor asked for.
                if idle.measuring && ctx.input(|i| i.raw.events.is_empty()) {
                    idle.frames += 1;
                    if idle.frames < 4 {
                        self.report
                            .lock()
                            .unwrap()
                            .steps
                            .push(format!("Causas de repaint: {:?}", ctx.repaint_causes()));
                    }
                }
                return;
            }
            if !idle.measuring {
                idle.measuring = true;
                idle.frames = 0;
                idle.deadline = Instant::now() + Duration::from_millis(500);
                wake_after(ctx, Duration::from_millis(500));
                return;
            }
            let frames = idle.frames;
            self.idle = None;
            self.report.lock().unwrap().steps.push(format!(
                "Repouso medido: {frames} atualizações espontâneas em 500 ms"
            ));
            if frames > 10 {
                self.fail(
                    ctx,
                    format!("Editor em repouso redesenhou {frames} vezes em 500 ms"),
                );
                return;
            }
        }
        if !self.events.is_empty() || self.pending_shot.is_some() {
            ctx.request_repaint();
            return;
        }
        if let Some((target, deadline)) = self.resize {
            let size = ctx.content_rect().size() * ctx.pixels_per_point();
            if (size - target).abs().max_elem() <= 1.5 {
                self.resize = None;
                self.wait = self.wait.max(10);
            } else if Instant::now() > deadline {
                self.fail(
                    ctx,
                    format!(
                        "A janela não chegou a {} × {} (está em {:.0} × {:.0})",
                        target.x, target.y, size.x, size.y
                    ),
                );
                return;
            } else {
                ctx.request_repaint();
                return;
            }
        }
        if self.wait > 0 {
            self.wait -= 1;
            ctx.request_repaint();
            return;
        }
        match self.step(ctx) {
            Ok(true) => {
                let mut report = self.report.lock().unwrap();
                report.done = true;
                self.finished = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Ok(false) => {}
            Err(error) => self.fail(ctx, error),
        }
        if self.idle.is_none() {
            ctx.request_repaint();
        }
    }
}

fn capture_surface(ctx: &egui::Context) -> Surface {
    let modal = ctx.memory(|m| m.top_modal_layer().and_then(|layer| m.area_rect(layer.id)));
    // With a modal open, egui sends clicks only to its layer and those above it (its popups and
    // tooltips), as `Memory::is_above_modal_layer` tells: their shapes are taken apart from
    // the rest, which is behind it whatever its geometry.
    let front: Vec<egui::LayerId> = if modal.is_some() {
        ctx.memory(|m| {
            m.layer_ids()
                .filter(|layer| m.is_above_modal_layer(*layer))
                .collect()
        })
    } else {
        Vec::new()
    };
    let (shapes, front_shapes) = ctx.graphics(|graphics| {
        let mut graphics = graphics.clone();
        let mut front_shapes: Vec<egui::epaint::ClippedShape> = Vec::new();
        for layer in &front {
            if let Some(list) = graphics.get_mut(*layer) {
                front_shapes.extend(std::mem::take(list).all_entries().cloned());
            }
        }
        (graphics.drain(&[], &Default::default()), front_shapes)
    });
    let mut surface = Surface {
        modal,
        dock: egui::containers::panel::PanelState::load(ctx, egui::Id::new("dock"))
            .map(|state| state.rect),
        pixels_per_point: ctx.pixels_per_point(),
        screen: Some(ctx.content_rect()),
        ..Default::default()
    };
    /// `in_modal`: from the open modal's layer or one above it.
    fn inspect(shape: &egui::Shape, clip: Rect, in_modal: bool, surface: &mut Surface) {
        match shape {
            egui::Shape::Text(text) => {
                let rect = text.visual_bounding_rect().intersect(clip);
                if rect.is_positive() {
                    surface.texts.push(TextTarget {
                        text: text.galley.text().to_owned(),
                        rect,
                        behind_modal: surface.modal.is_some() && !in_modal,
                        elided: text.galley.elided,
                    });
                }
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    inspect(shape, clip, in_modal, surface);
                }
            }
            // The logic canvas is behind any modal: a dialog's own frames of that fill (the
            // segmented controls') are not it.
            egui::Shape::Rect(rect) if rect.fill == crate::theme::BG_BASE && !in_modal => {
                surface.canvas = Some(rect.rect.intersect(clip))
            }
            egui::Shape::Rect(rect)
                if rect.fill == crate::theme::AXIS_X && (rect.rect.width() - 9.).abs() < 0.1 =>
            {
                surface.gizmo_x = Some(rect.rect.center());
            }
            egui::Shape::Rect(rect)
                if rect.fill == crate::theme::AXIS_Z && (rect.rect.width() - 9.).abs() < 0.1 =>
            {
                surface.gizmo_z = Some(rect.rect.center());
            }
            egui::Shape::Circle(circle)
                if circle.fill == crate::theme::ACCENT_BRIGHT
                    && (circle.radius - 6.).abs() < 0.1 =>
            {
                surface.direct_handle = Some(circle.center);
            }
            egui::Shape::Circle(circle)
                if circle.fill == Color32::WHITE && (circle.radius - 6.).abs() < 0.1 =>
            {
                surface.gizmo_uniform = Some(circle.center);
            }
            // Execution ports of logic nodes are white arrows.
            egui::Shape::Path(path) if path.fill == Color32::WHITE && path.points.len() == 3 => {
                let sum = path
                    .points
                    .iter()
                    .fold(Vec2::ZERO, |sum, p| sum + p.to_vec2());
                surface.ports.push((sum / 3.).to_pos2());
            }
            egui::Shape::Circle(circle)
                if circle.fill == crate::theme::AXIS_Z && (circle.radius - 6.).abs() < 0.1 =>
            {
                surface.gizmo_z = Some(circle.center)
            }
            egui::Shape::Circle(circle)
                if circle.fill == crate::theme::AXIS_X && (circle.radius - 6.).abs() < 0.1 =>
            {
                surface.gizmo_x = Some(circle.center)
            }
            egui::Shape::LineSegment { stroke, .. } if stroke.color == crate::theme::FOLD_LINE => {
                surface.fold_dashes += 1;
            }
            egui::Shape::Mesh(mesh) if matches!(mesh.texture_id, egui::TextureId::Managed(_)) => {
                let rect = mesh.calc_bounds().intersect(clip);
                if rect.width() > 100.
                    && rect.height() > 100.
                    && surface.png.is_none_or(|old| rect.area() > old.area())
                {
                    surface.png = Some(rect);
                }
            }
            egui::Shape::Mesh(mesh) if matches!(mesh.texture_id, egui::TextureId::User(_)) => {
                let rect = mesh.calc_bounds().intersect(clip);
                if rect.is_positive()
                    && surface
                        .native_viewport
                        .is_none_or(|old| rect.area() > old.area())
                {
                    surface.native_viewport = Some(rect);
                }
            }
            _ => {}
        }
    }
    for shape in shapes {
        inspect(&shape.shape, shape.clip_rect, false, &mut surface);
    }
    for shape in front_shapes {
        inspect(&shape.shape, shape.clip_rect, true, &mut surface);
    }
    if let Some(canvas) = surface.canvas {
        surface.ports.retain(|point| canvas.contains(*point));
    }
    surface
}

#[expect(
    clippy::disallowed_methods,
    reason = "QA copies its fixtures into folders of its own"
)]
fn copy_directory(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "Opens an inactive native WGPU window; injects input only into this app"]
#[cfg(target_os = "windows")]
fn native_editor_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = oxy_core::qa::output_dir("v0.2.1/regression");
    std::fs::create_dir_all(&output).unwrap();
    let fixture = std::env::temp_dir().join(format!("oxy-native-qa-{}", new_id()));
    copy_directory(&workspace.join("examples/validacao"), &fixture).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let result = report.clone();
    let artifacts = output.clone();
    let options = eframe::NativeOptions {
        persist_window: false,
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("OXY Engine — QA nativo isolado")
            .with_inner_size([1440., 900.])
            .with_min_inner_size([920., 600.])
            .with_active(false),
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "OXY Engine — QA nativo isolado",
        options,
        Box::new(move |cc| {
            Ok(Box::new(NativeQa::new(
                cc,
                fixture.join("project.oxy.json"),
                artifacts,
                result,
            )))
        }),
    )
    .unwrap();
    let report = report.lock().unwrap();
    let summary = format!(
        "Concluído: {}\nErro: {:?}\n\n{}\n\nCapturas: {:?}\n",
        report.done,
        report.error,
        report.steps.join("\n"),
        report.screenshots
    );
    std::fs::write(output.join("native-qa.txt"), &summary).unwrap();
    println!("{summary}");
    assert!(
        report.done && report.error.is_none(),
        "{}",
        report
            .error
            .as_deref()
            .unwrap_or("Janela fechada antes do fim")
    );
    assert_eq!(report.screenshots.len(), 14);
}

#[cfg(test)]
mod pick_tests {
    use super::*;

    fn text(text: &str, min: [f32; 2], max: [f32; 2], behind_modal: bool) -> TextTarget {
        TextTarget {
            text: text.into(),
            rect: Rect::from_min_max(min.into(), max.into()),
            behind_modal,
            elided: false,
        }
    }

    /// Preferências do editor over the Lógica at 920 × 600 and 80%: the logic toolbar's zoom
    /// reads 100% under the dialog, inside its rectangle, and the dialog's Escala chip sits in a
    /// frame painted as the canvas is; the chip is what a click on 100% means.
    #[test]
    fn the_modal_s_control_wins_over_the_same_text_under_it() {
        let surface = Surface {
            texts: vec![
                text("100%", [725., 66.6], [757.5, 76.6], true),
                text("100%", [730., 128.4], [755., 138.4], false),
                text("Restaurar 100%", [660., 855.9], [755., 865.9], false),
            ],
            canvas: Some(Rect::from_min_max([0., 40.].into(), [1150., 750.].into())),
            modal: Some(Rect::from_min_max([330., 57.].into(), [820., 693.].into())),
            ..Default::default()
        };
        assert_eq!(
            pick_text(&surface, "100%", false, true),
            Some(Pos2::new(742.5, 133.4))
        );
    }

    /// Without a modal, a control outside the graph wins over the same text on the canvas, and
    /// then the highest one.
    #[test]
    fn without_a_modal_the_graph_loses_then_the_highest_wins() {
        let surface = Surface {
            texts: vec![
                text("Andar", [100., 50.], [140., 60.], false),
                text("Andar", [1200., 300.], [1240., 310.], false),
                text("Andar", [1200., 400.], [1240., 410.], false),
            ],
            canvas: Some(Rect::from_min_max([0., 40.].into(), [1100., 800.].into())),
            ..Default::default()
        };
        assert_eq!(
            pick_text(&surface, "Andar", false, true),
            Some(Pos2::new(1220., 305.))
        );
        assert_eq!(
            pick_text(&surface, "Andar", true, true),
            Some(Pos2::new(120., 55.))
        );
        // Off the Lógica, the canvas is no reason to lose.
        assert_eq!(
            pick_text(&surface, "Andar", false, false),
            Some(Pos2::new(120., 55.))
        );
    }
}
