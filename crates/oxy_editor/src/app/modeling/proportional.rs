//! Edição proporcional: the session switch and its options, the weights a component Move,
//! Rotate or Scale takes along, and what the view draws of them. The weights and the motion are
//! `oxy_core::geometry::proportional`; this module decides when they are computed and shows them.
//!
//! The weights are computed once per gesture, from the immutable `Preview.source`, and again
//! only when the switch, the radius or the shape changes. With no preview an idle copy keyed by
//! the mesh, the selection and the setting keeps the ring, the dots and the status line, and the
//! press of a handle reuses it. The two never mix: a preview draws only its own weights, at the
//! moving positions looked up by vertex id.
use super::*;
use crate::theme;
use oxy_core::geometry::proportional::{
    self as core, Falloff, Field, MAX_RADIUS, MIN_RADIUS, Motion, Reach, Weights,
};
use oxy_core::scene_view::SceneView;
use oxy_render::{CameraState, ScenePicker, collider_debug::project};
use std::collections::HashMap;
use std::sync::Arc;

/// The tooltip of the switch, in the toolbar and in the Malha menu.
pub(super) const TIP: &str = "Edição proporcional (O): mover, girar ou escalar componentes também \
     leva os pontos em volta, cada vez menos até a borda do raio.";
/// The name of the arrow beside the switch, which opens the options.
pub(super) const OPTIONS: &str = "Opções da edição proporcional";
/// Said when a radius typed in the options is out of range; the old one stays.
pub(super) const RADIUS_RANGE: &str = "O raio vai de 0,01 m a 100 m.";
const COMPONENT_MODES: &str = "vale nos modos Face, Aresta e Vértice";
/// The toast of O while a radius can be worked out, before that radius.
const ON_RADIUS: &str = "Edição proporcional ligada · raio ";
const KEPT_LAST: &str = "A posição final cruzaria uma face; ficou a última posição válida.";
const KEPT_LAST_SCALE: &str =
    "Com a edição proporcional, a escala precisa ser maior que zero; ficou a última escala válida.";
/// The two keys are joined by no-break spaces, so a line never ends between them.
const OPTIONS_HINT: &str =
    "Ao arrastar, a roda do mouse muda o raio; fora do arrasto, [\u{a0}e\u{a0}].";
/// What the popover and the card say of a radius measured in the plane of a ready view.
pub(super) fn view_note(view: &str) -> String {
    format!("Na vista {view}, o raio mede como a vista vê.")
}
/// The Raio field of the options before any radius can be worked out.
const AUTOMATIC_TIP: &str = "Automático: um quarto do maior lado da peça, calculado quando houver \
     componentes selecionados e fixo para essa peça até a OXY fechar. Digite um valor para \
     escolher o raio.";
/// One notch of the wheel, or one press of [ or ], multiplies or divides the radius by this.
pub(super) const STEP: f32 = 1.2;
/// The automatic radius, as a share of the largest world side of the piece being edited.
const AUTOMATIC_SHARE: f32 = 0.25;
/// Selections of up to this many vertices get one ring each; larger ones, one at the middle.
const RINGS: usize = 8;
/// Weight dots one frame draws; past this only the ring shows.
const DOT_BUDGET: usize = 4096;
/// Visibility rays a frame of a drag may spend on the dots. Without a drag the test runs once
/// for up to [`DOT_BUDGET`] dots and is kept until the view or the weights change; a drag that
/// pressed on those weights reuses it.
const SEEN_RAYS: usize = 1024;
/// How much of its colour a dot behind the piece, or one not tested, keeps.
const BEHIND: f32 = 0.35;
/// A weight dot: its colour, its radius, clearly over the vertex markers, and the opacity of
/// the lightest weight, out of 255, before the full one at weight 1.
const DOT: egui::Color32 = egui::Color32::from_rgb(91, 143, 214);
const DOT_RADIUS: f32 = 4.5;
const DOT_ALPHA_FLOOR: f32 = 70.;

/// The widest the content of the options' popover gets, inside its 12-point margin, as on the
/// approved board.
pub(super) const POPOVER_WIDTH: f32 = 288.;
/// The Forma buttons of the card: each this wide, with the curve drawn this big; narrower
/// than the board's 34 so the shape's name still fits beside them in the 290-point panel.
pub(super) const SHAPE_CELL: f32 = 26.;
pub(super) const SHAPE_GLYPH: Vec2 = Vec2::new(22., 14.);

/// The three shapes in the order the options show them, with their names and tips.
pub(super) const SHAPES: [(Falloff, crate::icons::Icon, &str, &str); 3] = [
    (
        Falloff::Smooth,
        crate::icons::Icon::FalloffSmooth,
        "Suave",
        "Suave: os vizinhos acompanham numa curva macia (padrão).",
    ),
    (
        Falloff::Round,
        crate::icons::Icon::FalloffRound,
        "Redonda",
        "Redonda: quase tudo no raio vai junto e cai perto da borda; bom para estufar.",
    ),
    (
        Falloff::Sharp,
        crate::icons::Icon::FalloffSharp,
        "Pontuda",
        "Pontuda: só os mais perto acompanham; bom para pontas.",
    ),
];
pub(super) const CONNECTED_TIP: &str = "Só leva os pontos ligados à seleção pelas arestas: \
     partes soltas e o outro lado de uma cintura ficam parados, mesmo perto.";

/// The name of `falloff`, as the options and the card show it.
pub(super) fn falloff_name(falloff: Falloff) -> &'static str {
    SHAPES
        .iter()
        .find(|(shape, ..)| *shape == falloff)
        .map_or("Suave", |(_, _, name, _)| name)
}

/// Where a label of `size` goes in `view`, beside a ring whose corners are `out` points across
/// and down from `around`: at its upper right or, where that is under the axes in the corner of
/// the view, the `ball`, at another corner, or else at the left of the axes.
fn label_place(view: Rect, ball: Option<Rect>, around: Pos2, out: f32, size: Vec2) -> Rect {
    let corner = |across: f32, down: f32| {
        let at = around + Vec2::new(across, down) * out;
        let left = if across > 0. {
            at.x + 4.
        } else {
            at.x - 4. - size.x
        };
        let top = if down < 0. { at.y - size.y } else { at.y };
        Rect::from_min_size(egui::pos2(left, top), size)
    };
    let kept = |chip: Rect| {
        let min = chip.min.clamp(view.min, (view.max - size).max(view.min));
        Rect::from_min_size(min, size)
    };
    let first = kept(corner(1., -1.));
    let Some(ball) = ball.map(|ball| ball.expand(4.)) else {
        return first;
    };
    if !ball.intersects(first) {
        return first;
    }
    [(-1., -1.), (1., 1.), (-1., 1.)]
        .map(|(across, down)| corner(across, down))
        .into_iter()
        .find(|chip| view.contains_rect(*chip) && !ball.intersects(*chip))
        .unwrap_or_else(|| kept(first.translate(Vec2::new(ball.left() - first.right(), 0.))))
}

/// "0,40 m": a radius as the person reads it.
pub(super) fn metres(radius: f32) -> String {
    format!("{radius:.2} m").replace('.', ",")
}

/// A distance rounded up to the centimetre, so that a radius of that many metres takes the
/// vertex it measures; past the largest radius, said in words.
pub(super) fn metres_up(distance: f32) -> String {
    if distance > MAX_RADIUS {
        return "mais de 100 m".into();
    }
    // The margin only absorbs the f32 noise of a value already on a centimetre.
    let cents = (f64::from(distance) * 100. - 1e-4).ceil().max(1.);
    format!("{:.2} m", cents / 100.).replace('.', ",")
}

/// How a count of the vertices taken along is said.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Count {
    /// The status line with no gesture: what the next one would move.
    InReach,
    /// The status line during a drag.
    Following,
    /// The card of the operation.
    Moved,
}
fn counted(n: usize, count: Count) -> String {
    match (count, n == 1) {
        (Count::InReach, true) => "1 ponto no raio".into(),
        (Count::InReach, false) => format!("{n} pontos no raio"),
        (Count::Following, true) => "1 ponto acompanha".into(),
        (Count::Following, false) => format!("{n} pontos acompanham"),
        (Count::Moved, true) => "moveu também 1 ponto".into(),
        (Count::Moved, false) => format!("moveu também {n} pontos"),
    }
}

/// What `weights` take along, said for the status line or the card: the count, or why nothing
/// moves with the selection. `vertices` is how many the piece has.
pub(super) fn reach_text(
    weights: &Weights,
    vertices: usize,
    connected: bool,
    count: Count,
) -> String {
    if weights.affected() > 0 {
        return counted(weights.affected(), count);
    }
    if weights.selected() >= vertices {
        return "todos os pontos já estão selecionados".into();
    }
    match weights.nearest_outside() {
        Some(distance) => format!(
            "nenhum ponto no raio (o mais perto está a {})",
            metres_up(distance)
        ),
        None if connected => "nenhum outro ponto na parte ligada".into(),
        None => "nenhum outro ponto na peça".into(),
    }
}

/// "Proporcional · raio 0,40 m · …": the segment of the status line and the note of the card.
pub(super) fn segment(radius: f32, rest: &str) -> String {
    format!("Proporcional · raio {} · {rest}", metres(radius))
}

/// The automatic radius: a quarter of the largest world side of `mesh` placed by `world`, to
/// the centimetre and within the limits.
pub(super) fn automatic_radius(mesh: &EditableMesh, world: Mat4) -> f32 {
    let Some((min, max)) = mesh.prepared().bounds else {
        return MIN_RADIUS;
    };
    let corners = (0..8).map(|i| {
        world.transform_point3(Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        ))
    });
    let (low, high) = corners.fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(low, high), p| (low.min(p), high.max(p)),
    );
    let side = (high - low).max_element();
    if !side.is_finite() {
        return MIN_RADIUS;
    }
    ((side * AUTOMATIC_SHARE * 100.).round() / 100.).clamp(MIN_RADIUS, MAX_RADIUS)
}

/// `radius` after `steps` notches (fractions from a touchpad), within the limits.
pub(super) fn stepped(radius: f32, steps: f32) -> f32 {
    if !steps.is_finite() {
        return radius;
    }
    (radius * STEP.powf(steps.clamp(-64., 64.))).clamp(MIN_RADIUS, MAX_RADIUS)
}

/// Takes every wheel event out of `input`, before egui sees it, and answers their notches.
pub(super) fn take_wheel(input: &mut egui::RawInput, pixels_per_point: f32) -> f32 {
    let mut steps = 0.;
    input.events.retain(|event| match event {
        egui::Event::MouseWheel { unit, delta, .. } => {
            steps += super::super::navigation::wheel_steps(*unit, *delta, pixels_per_point);
            false
        }
        _ => true,
    });
    steps
}

/// What a key asks of the edição proporcional.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ProportionalKey {
    /// O, alone and once for each press.
    Toggle,
    /// [ and ], with Pintura's rule; only while the switch is on.
    Radius { larger: bool },
}
pub(super) fn proportional_key(input: &egui::InputState, on: bool) -> Option<ProportionalKey> {
    if input.modifiers.is_none() && crate::widgets::pressed_once(input, egui::Key::O) {
        return Some(ProportionalKey::Toggle);
    }
    if !on {
        return None;
    }
    crate::widgets::bracket_step(input).map(|larger| ProportionalKey::Radius { larger })
}

/// Everything a Transform preview's result depends on: its values and its edição proporcional.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Setting {
    pub(super) values: [f32; 3],
    pub(super) on: bool,
    pub(super) reach: Reach,
}

/// Where the rings of the radius go, in world space: around each selected vertex, or around
/// their middle past [`RINGS`]. Worked out once with the weights, never per frame.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Rings {
    centres: Vec<Vec3>,
    middle: Vec3,
}
impl Rings {
    fn of(mesh: &EditableMesh, world: Mat4, selection: &Components) -> Option<Self> {
        let seeds: Vec<Vec3> = selection
            .vertices(mesh)
            .iter()
            .filter_map(|id| mesh.position(*id))
            .map(|p| world.transform_point3(p))
            .collect();
        if seeds.is_empty() {
            return None;
        }
        let middle = seeds.iter().sum::<Vec3>() / seeds.len() as f32;
        let centres = if seeds.len() <= RINGS {
            seeds
        } else {
            vec![middle]
        };
        Some(Self { centres, middle })
    }
}

/// The setting a Transform preview runs with, and its weights from `Preview.source`.
#[derive(Clone)]
pub(super) struct Gesture {
    pub(super) on: bool,
    pub(super) reach: Reach,
    /// The direction of the ready orthographic view the gesture started in: distances are
    /// measured in the plane facing it.
    pub(super) view: Option<Vec3>,
    /// The name of that view, as the card says it.
    pub(super) view_name: Option<&'static str>,
    field: Option<Arc<Field>>,
    weights: Option<Result<Arc<Weights>, String>>,
    rings: Option<Rings>,
    /// The last setting whose preview the mesh accepted, values, switch and reach together: a
    /// release on an error goes back to it.
    pub(super) last_valid: Option<Setting>,
    /// Faces the last accepted preview left folded that the source did not have.
    new_folds: usize,
}
impl Gesture {
    pub(super) fn off() -> Self {
        Self {
            on: false,
            reach: Reach {
                radius: 0.5,
                falloff: Falloff::Smooth,
                connected: true,
            },
            view: None,
            view_name: None,
            field: None,
            weights: None,
            rings: None,
            last_valid: None,
            new_folds: 0,
        }
    }
}

/// What the idle copy of the weights was computed for.
#[derive(Clone, PartialEq)]
struct Key {
    entity: Id,
    revision: u64,
    world: Mat4,
    selection: Components,
    reach: Reach,
    view: Option<Vec3>,
}
struct Shown {
    key: Key,
    weights: Result<Arc<Weights>, String>,
    rings: Option<Rings>,
    vertices: usize,
}
/// How a weight dot is drawn: seen, behind the piece, or not tested (drawn as faint as behind,
/// so a dot never claims to be in sight without a test).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sight {
    Seen,
    Behind,
    Untested,
}
/// The sight of each dot of `weights`, in their order, for one view.
struct Seen {
    weights: Arc<Weights>,
    camera: Mat4,
    rect: Rect,
    /// The last command and the length of the undo: another piece moved changes them.
    history: (Option<u64>, usize),
    sights: Vec<Sight>,
}
/// The switch, which lasts the session only, and the idle copy of the weights.
#[derive(Default)]
pub(super) struct Session {
    pub(super) on: bool,
    field: Option<Arc<Field>>,
    shown: Option<Shown>,
    seen: Option<Seen>,
    /// A radius, shape or "Só a parte ligada" changed and is not in the preferences file yet.
    unsaved: bool,
    /// The automatic radius of each piece, fixed the first time it was worked out.
    automatic: HashMap<Id, f32>,
}

impl Preview {
    fn transforms(&self) -> bool {
        matches!(self.operation, Operation::Transform(_))
    }
    /// The weights this Transform moves with; none with the switch off for it.
    pub(super) fn proportional_weights(&self) -> Option<&Weights> {
        self.proportional_arc().map(|weights| &**weights)
    }
    fn proportional_arc(&self) -> Option<&Arc<Weights>> {
        if !self.transforms() || !self.proportional.on {
            return None;
        }
        match &self.proportional.weights {
            Some(Ok(weights)) => Some(weights),
            _ => None,
        }
    }
    /// Turns the edição proporcional of a Transform on or off and sets its reach. The weights
    /// are computed again only when they are needed and the reach changed.
    pub(super) fn set_proportional(&mut self, on: bool, reach: Reach) {
        if !self.transforms() {
            return;
        }
        let gesture = &mut self.proportional;
        let before = (gesture.on, gesture.reach);
        if gesture.reach != reach {
            gesture.weights = None;
        }
        gesture.on = on;
        gesture.reach = reach;
        if on && gesture.weights.is_none() {
            self.compute_weights();
        }
        if before.0 != on || on && before.1 != reach {
            self.previous = [f32::NAN; 3];
        }
    }
    fn compute_weights(&mut self) {
        let field = match &self.proportional.field {
            Some(field) if field.matches(&self.source, self.world) => field.clone(),
            _ => Arc::new(Field::new(&self.source, self.world)),
        };
        let weights = core::weights(
            &self.source,
            &field,
            &self.selection,
            self.proportional.reach,
            self.proportional.view,
        );
        self.proportional.weights = Some(weights.map(Arc::new));
        self.proportional.field = Some(field);
        if self.proportional.rings.is_none() {
            self.proportional.rings = Rings::of(&self.source, self.world, &self.selection);
        }
    }
    /// The source with `tool` applied by the current values: with the edição proporcional, by
    /// its weights; otherwise exactly the plain transform, with the matrix built as before.
    pub(super) fn transform_mesh(&self, tool: Gizmo) -> Result<EditableMesh, String> {
        let center = if self.global {
            self.world.transform_point3(self.center)
        } else {
            self.center
        };
        if self.proportional.on {
            match &self.proportional.weights {
                Some(Ok(weights)) => {
                    let values = Vec3::from(self.values);
                    let motion = match tool {
                        Gizmo::Move => Motion::Move(values),
                        Gizmo::Rotate => Motion::Rotate {
                            center,
                            degrees: values,
                        },
                        Gizmo::Scale => Motion::Scale {
                            center,
                            factor: values,
                        },
                    };
                    let space = if self.global {
                        self.world
                    } else {
                        Mat4::IDENTITY
                    };
                    return core::transform(&self.source, weights, motion, space);
                }
                Some(Err(error)) => return Err(error.clone()),
                None => {}
            }
        }
        let delta = match tool {
            Gizmo::Move => Mat4::from_translation(Vec3::from(self.values)),
            Gizmo::Rotate => {
                Mat4::from_translation(center)
                    * Mat4::from_quat(glam::Quat::from_euler(
                        glam::EulerRot::XYZ,
                        self.values[0].to_radians(),
                        self.values[1].to_radians(),
                        self.values[2].to_radians(),
                    ))
                    * Mat4::from_translation(-center)
            }
            Gizmo::Scale => {
                Mat4::from_translation(center)
                    * Mat4::from_scale(Vec3::from(self.values))
                    * Mat4::from_translation(-center)
            }
        };
        let delta = if self.global {
            self.world.inverse() * delta * self.world
        } else {
            delta
        };
        oxy_core::geometry::edit::transform(&self.source, &self.selection, delta)
    }
    /// The values and the edição proporcional this Transform previews with now.
    fn setting(&self) -> Setting {
        Setting {
            values: self.values,
            on: self.proportional.on,
            reach: self.proportional.reach,
        }
    }
    /// Keeps what a Transform preview gave: accepted, its setting is the last valid one, and
    /// the faces it folded are counted for the card.
    pub(super) fn note_transform(&mut self, result: &Result<EditableMesh, String>) {
        if !self.transforms() {
            return;
        }
        if let Ok(mesh) = result {
            self.proportional.last_valid = Some(self.setting());
            self.proportional.new_folds = if self.proportional.on {
                let before = &self.source.prepared().folded;
                let after = &mesh.prepared().folded;
                after.iter().filter(|face| !before.contains(*face)).count()
            } else {
                0
            };
        }
    }
    /// The setting a release on an error would go back to: the last valid one, when the
    /// gesture used the edição proporcional and that setting differs from the current one. A
    /// plain gesture is cancelled, as without the switch.
    fn revertible(&self) -> Option<Setting> {
        let last = self.proportional.last_valid?;
        (self.transforms() && (self.proportional.on || last.on) && last != self.setting())
            .then_some(last)
    }
    /// On a release with an error, a proportional Transform goes back to its last valid
    /// setting (values, switch and reach) instead of being cancelled. Answers what to say then.
    pub(super) fn revert_to_last_valid(&mut self) -> Option<&'static str> {
        self.error.as_ref()?;
        let last = self.revertible()?;
        // Only the core's refusal of a factor at or below zero speaks of the scale.
        let refused_scale = self.proportional.on
            && self.operation == Operation::Transform(Gizmo::Scale)
            && self.values.iter().any(|v| *v <= 0.);
        self.values = last.values;
        self.set_proportional(last.on, last.reach);
        self.previous = [f32::NAN; 3];
        self.error = None;
        Some(if refused_scale {
            KEPT_LAST_SCALE
        } else {
            KEPT_LAST
        })
    }
    /// The status title of a proportional Transform: the gesture and what it moves.
    pub(super) fn proportional_title(&self) -> Option<String> {
        let Operation::Transform(tool) = self.operation else {
            return None;
        };
        if !self.proportional.on {
            return None;
        }
        let verb = match tool {
            Gizmo::Move => "Movendo",
            Gizmo::Rotate => "Girando",
            Gizmo::Scale => "Escalando",
        };
        let (one, many) = match self.selection.mode {
            Mode::Face => ("face", "faces"),
            Mode::Edge => ("aresta", "arestas"),
            _ => ("vértice", "vértices"),
        };
        let n = self.selection.ids.len();
        let what = if n == 1 {
            one.to_owned()
        } else {
            format!("{n} {many}")
        };
        Some(format!("{verb} {what} · proporcional"))
    }
    /// The card's note when the last accepted preview folded faces around the selection.
    pub(super) fn folds_note(&self) -> Option<String> {
        self.proportional_weights()?;
        match self.proportional.new_folds {
            0 => None,
            1 => Some(
                "1 face em volta ficou dobrada; selecione-a e use Shift+D se quiser trocar a \
                 diagonal."
                    .into(),
            ),
            k => Some(format!(
                "{k} faces em volta ficaram dobradas; selecione-as e use Shift+D se quiser \
                 trocar a diagonal."
            )),
        }
    }
    /// Whether [ and ] adjust this committed operation instead of the session's radius: a
    /// proportional Transform whose selection is still the person's.
    pub(super) fn amends_with_brackets(&self, selection: &Components) -> bool {
        self.transforms() && self.proportional.on && self.selection == *selection
    }
    /// The note of the card: the radius and what the operation took along.
    pub(super) fn proportional_note(&self) -> Option<String> {
        let weights = self.proportional_weights()?;
        let reach = self.proportional.reach;
        let text = reach_text(
            weights,
            self.source.data().vertices.len(),
            reach.connected,
            Count::Moved,
        );
        Some(segment(reach.radius, &text))
    }
    /// The hint of the status line while this Transform is in preview, with the switch on. The
    /// title already says "proporcional": the hint starts at the radius.
    pub(super) fn proportional_hint(&self) -> Option<String> {
        if !self.transforms() || !self.proportional.on {
            return None;
        }
        if let Some(error) = &self.error {
            let error = error.trim_end_matches('.');
            // Promised only when a release would really go back to something else.
            return Some(if self.revertible().is_some() {
                format!("{error} · soltar mantém a última posição válida")
            } else {
                error.to_owned()
            });
        }
        let reach = self.proportional.reach;
        let taken = match &self.proportional.weights {
            Some(Ok(weights)) => reach_text(
                weights,
                self.source.data().vertices.len(),
                reach.connected,
                Count::Following,
            ),
            Some(Err(error)) => error.trim_end_matches('.').to_owned(),
            None => String::new(),
        };
        let action = if self.drag.is_some() {
            "roda do mouse muda o raio · Esc cancela"
        } else {
            "arraste a alça ou digite um valor · Enter aplica · Esc cancela"
        };
        let radius = format!("raio {}", metres(reach.radius));
        Some(
            [radius.as_str(), taken.as_str(), action]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
        )
    }
}

/// The parts of a reach that differ from `before` to `after`, each with its new value.
fn changed_parts(before: Reach, after: Reach) -> (Option<f32>, Option<Falloff>, Option<bool>) {
    (
        (before.radius != after.radius).then_some(after.radius),
        (before.falloff != after.falloff).then_some(after.falloff),
        (before.connected != after.connected).then_some(after.connected),
    )
}

/// The radius the person chose, if they did with the field, the wheel or the brackets.
fn explicit_radius(preferences: &super::super::preferences::Preferences) -> Option<f32> {
    preferences
        .proportional_radius_set
        .then_some(preferences.proportional_radius)
}
/// The setting of the session: the chosen radius, or else `automatic` (asked only then), with
/// the chosen shape and "Só a parte ligada".
fn reach_for(
    preferences: &super::super::preferences::Preferences,
    automatic: impl FnOnce() -> f32,
) -> Reach {
    Reach {
        radius: explicit_radius(preferences).unwrap_or_else(automatic),
        falloff: preferences.proportional_falloff,
        connected: preferences.proportional_connected,
    }
}
/// The automatic radius of the piece `entity`, worked out from `mesh` placed by `world` the
/// first time and then kept for the session: a move that grows the piece leaves the radius of
/// the next one, and what the toast of O said, as they were.
fn fixed_automatic(
    fixed: &mut HashMap<Id, f32>,
    entity: &Id,
    mesh: &EditableMesh,
    world: Mat4,
) -> f32 {
    *fixed
        .entry(entity.clone())
        .or_insert_with(|| automatic_radius(mesh, world))
}

impl Editor {
    fn explicit_radius(&self) -> Option<f32> {
        explicit_radius(&self.preferences)
    }
    fn session_reach(&mut self, entity: &Id, mesh: &EditableMesh, world: Mat4) -> Reach {
        let fixed = &mut self.modeling.proportional.automatic;
        reach_for(&self.preferences, || {
            fixed_automatic(fixed, entity, mesh, world)
        })
    }
    /// The radius the session shows. An automatic one needs a piece in a component mode with
    /// something selected: it is never made up in Object mode or from nothing.
    pub(super) fn session_radius(&mut self) -> Option<f32> {
        if let Some(radius) = self.explicit_radius() {
            return Some(radius);
        }
        if !self.components_active() || self.modeling.selection.ids.is_empty() {
            return None;
        }
        let mesh = self.model_source().ok()?;
        let id = self.selected.clone()?;
        let world = self.scene().world_matrix(&id).ok()?;
        Some(fixed_automatic(
            &mut self.modeling.proportional.automatic,
            &id,
            &mesh,
            world,
        ))
    }
    /// The direction of the ready orthographic view the camera is in, if any.
    fn measuring_view(&self) -> Option<Vec3> {
        (self.camera.orthographic_3d() && self.camera.current_view().is_some())
            .then(|| self.camera.forward())
    }
    /// The name of the ready view [`Self::measuring_view`] measures in.
    fn measuring_view_name(&self) -> Option<&'static str> {
        self.camera
            .current_view()
            .filter(|_| self.camera.orthographic_3d())
            .map(super::super::viewport_controls::view_name)
    }
    /// Fills a Transform just armed with the session's setting, reusing the idle weights when
    /// they were computed for the same mesh, selection and setting.
    pub(super) fn arm_proportional(&mut self) {
        let view = self.measuring_view();
        let view_name = self.measuring_view_name();
        let Some(p) = self.modeling.preview.as_ref().filter(|p| p.transforms()) else {
            return;
        };
        let fixed = &mut self.modeling.proportional.automatic;
        let reach = reach_for(&self.preferences, || {
            fixed_automatic(fixed, &p.entity, &p.source, p.world)
        });
        let session = &self.modeling.proportional;
        let key = Key {
            entity: p.entity.clone(),
            revision: p.source.revision(),
            world: p.world,
            selection: p.selection.clone(),
            reach,
            view,
        };
        let shown = session.shown.as_ref().filter(|shown| shown.key == key);
        let weights = shown.map(|shown| shown.weights.clone());
        let rings = shown.and_then(|shown| shown.rings.clone());
        let field = session
            .field
            .clone()
            .filter(|field| field.matches(&p.source, p.world));
        let on = session.on;
        let p = self.modeling.preview.as_mut().unwrap();
        p.proportional = Gesture {
            on: false,
            reach,
            view,
            view_name,
            field,
            weights,
            rings,
            last_valid: None,
            new_folds: 0,
        };
        p.set_proportional(on, reach);
    }
    /// O: the switch, with a toast that says the radius. A Transform in preview follows it.
    pub(super) fn toggle_proportional(&mut self) {
        let on = !self.modeling.proportional.on;
        self.modeling.proportional.on = on;
        let mut radius = None;
        if let Some(p) = self.modeling.preview.as_mut().filter(|p| p.transforms()) {
            let reach = p.proportional.reach;
            p.set_proportional(on, reach);
            radius = Some(reach.radius);
        }
        self.refresh_transform_preview();
        let text = if !on {
            "Edição proporcional desligada".to_owned()
        } else if !self.components_active() {
            format!("Edição proporcional ligada · {COMPONENT_MODES}")
        } else if let Some(radius) = radius.or_else(|| self.session_radius()) {
            format!("{ON_RADIUS}{}", metres(radius))
        } else {
            "Edição proporcional ligada".to_owned()
        };
        // A toast that goes by itself: no failure, so neither the Console nor the Avisos.
        self.inform(text);
    }
    /// A Transform in preview whose setting changed shows it now, unless a drag will on its
    /// next frame.
    fn refresh_transform_preview(&mut self) {
        if self
            .modeling
            .preview
            .as_ref()
            .is_some_and(|p| p.transforms() && p.started && p.drag.is_none())
        {
            self.update_mesh_preview();
        }
    }
    /// Changes the reach of the Transform in preview, if there is one.
    fn reshape_preview(&mut self, change: impl FnOnce(&mut Reach)) {
        if let Some(p) = self.modeling.preview.as_mut().filter(|p| p.transforms()) {
            let mut reach = p.proportional.reach;
            change(&mut reach);
            let on = p.proportional.on;
            p.set_proportional(on, reach);
        }
        self.refresh_transform_preview();
    }
    /// Keeps what the person chose for this session and the next ones; `None` leaves that part
    /// as it was. A pending change of the preferences dialog takes it too, so Aplicar does not
    /// turn it back.
    fn remember_proportional(
        &mut self,
        radius: Option<f32>,
        falloff: Option<Falloff>,
        connected: Option<bool>,
    ) {
        for preferences in
            std::iter::once(&mut self.preferences).chain(&mut self.pending_preferences)
        {
            if let Some(radius) = radius {
                preferences.proportional_radius = radius.clamp(MIN_RADIUS, MAX_RADIUS);
                preferences.proportional_radius_set = true;
            }
            if let Some(falloff) = falloff {
                preferences.proportional_falloff = falloff;
            }
            if let Some(connected) = connected {
                preferences.proportional_connected = connected;
            }
        }
        self.modeling.proportional.unsaved = true;
        // The toast of O said the radius it had then; it follows the new one while it shows.
        if let Some(radius) = radius {
            let radius = radius.clamp(MIN_RADIUS, MAX_RADIUS);
            self.revise_inform(ON_RADIUS, format!("{ON_RADIUS}{}", metres(radius)));
        }
    }
    /// The radius the person chose with the options, the wheel or the brackets.
    pub(super) fn set_proportional_radius(&mut self, radius: f32) {
        let radius = radius.clamp(MIN_RADIUS, MAX_RADIUS);
        self.remember_proportional(Some(radius), None, None);
        self.reshape_preview(|reach| reach.radius = radius);
    }
    pub(super) fn set_proportional_falloff(&mut self, falloff: Falloff) {
        self.remember_proportional(None, Some(falloff), None);
        self.reshape_preview(|reach| reach.falloff = falloff);
    }
    pub(super) fn set_proportional_connected(&mut self, connected: bool) {
        self.remember_proportional(None, None, Some(connected));
        self.reshape_preview(|reach| reach.connected = connected);
    }
    /// What the card of an operation changed of its edição proporcional becomes the session's
    /// setting too, as the next default: only the parts that changed, so a shape chosen in the
    /// options since that operation is not turned back by a new radius on its card.
    pub(super) fn adopt_card_reach(&mut self, before: Reach, after: Reach) {
        if before == after {
            return;
        }
        let (radius, falloff, connected) = changed_parts(before, after);
        self.remember_proportional(radius, falloff, connected);
    }
    /// `steps` notches of the wheel or presses of [ and ]: the radius of the Transform in
    /// preview, or the session's.
    pub(super) fn step_proportional_radius(&mut self, steps: f32) {
        let base = match self.modeling.preview.as_ref().filter(|p| p.transforms()) {
            Some(p) => Some(p.proportional.reach.radius),
            None => self.session_radius(),
        };
        match base {
            Some(radius) => self.set_proportional_radius(stepped(radius, steps)),
            None => {
                self.warn("Selecione componentes da peça para mudar o raio da edição proporcional.")
            }
        }
    }
    /// [ or ]. Right after a proportional Transform, with the same selection, they adjust that
    /// operation as its card would: still one step in the undo. Otherwise they change the radius
    /// of the session, or of the drag in progress.
    pub(super) fn proportional_bracket(&mut self, larger: bool) {
        let steps = if larger { 1. } else { -1. };
        if self.modeling.preview.is_none() && self.amend_proportional_radius(steps) {
            return;
        }
        self.step_proportional_radius(steps);
    }
    fn amend_proportional_radius(&mut self, steps: f32) -> bool {
        self.validate_last_mesh_operation();
        let Some(last) = self.modeling.last_operation.as_ref() else {
            return false;
        };
        if !last.source.amends_with_brackets(&self.modeling.selection) {
            return false;
        }
        let mut candidate = last.source.clone();
        let before = candidate.proportional.reach.radius;
        let radius = stepped(before, steps);
        let reach = Reach {
            radius,
            ..candidate.proportional.reach
        };
        candidate.set_proportional(true, reach);
        // A radius that does not work leaves the operation as it was applied, said as such:
        // going back to its own last valid setting would apply the same step again.
        candidate.proportional.last_valid = None;
        candidate.amendment = Some(last.command);
        candidate.numeric_edit = true;
        candidate.previous = [f32::NAN; 3];
        self.modeling.preview = Some(candidate);
        self.update_mesh_preview();
        let refused = self.modeling.preview.as_ref().and_then(|p| p.error.clone());
        if let Some(error) = refused {
            self.cancel_mesh_operation();
            let error = error.trim_end_matches('.');
            self.warn(format!("{error}. O raio ficou em {}.", metres(before)));
            return true;
        }
        self.confirm_mesh_operation();
        // As an edit of the card, the radius becomes the session's too, once it is applied;
        // the shape and "Só a parte ligada" stay as the person last chose them.
        let applied = self.modeling.preview.is_none()
            && self
                .modeling
                .last_operation
                .as_ref()
                .is_some_and(|last| last.source.proportional.reach.radius == radius);
        if applied {
            self.remember_proportional(Some(radius), None, None);
        }
        true
    }
    /// Whether the wheel belongs to the radius: a proportional Transform being dragged.
    fn proportional_wheel_owned(&self) -> bool {
        self.modeling_active()
            && self
                .modeling
                .preview
                .as_ref()
                .is_some_and(|p| p.transforms() && p.proportional.on && p.drag.is_some())
    }
    /// Runs before egui sees the input: while the wheel belongs to the radius, its events are
    /// taken out, so nothing zooms or scrolls with them, now or on the frames after.
    pub(in crate::app) fn proportional_wheel(
        &mut self,
        ctx: &egui::Context,
        input: &mut egui::RawInput,
    ) {
        if !self.proportional_wheel_owned() {
            return;
        }
        let steps = take_wheel(input, ctx.pixels_per_point());
        if steps != 0. {
            self.step_proportional_radius(steps);
        }
    }
    /// O, [ and ] in Modelagem, also during a drag. Answers whether a key was taken.
    pub(super) fn proportional_shortcuts(&mut self, ctx: &egui::Context) -> bool {
        let on = self.modeling.proportional.on;
        match ctx.input(|i| proportional_key(i, on)) {
            Some(ProportionalKey::Toggle) => self.toggle_proportional(),
            Some(ProportionalKey::Radius { larger }) => self.proportional_bracket(larger),
            None => return false,
        }
        true
    }
    /// Before the status line is drawn: the idle weights follow the mesh, the selection and the
    /// setting, and a changed setting goes to the preferences file once nothing is being held.
    pub(in crate::app) fn proportional_frame(&mut self, ctx: &egui::Context) {
        self.save_proportional(ctx);
        let box_dragging = self
            .modeling
            .selection_gesture
            .as_ref()
            .is_some_and(|g| g.dragging);
        if !self.modeling.proportional.on
            || !self.components_active()
            || self.modeling.preview.is_some()
            || self.modeling.selection.ids.is_empty()
            || box_dragging
        {
            return;
        }
        let Ok(mesh) = self.model_source() else {
            return;
        };
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Ok(world) = self.scene().world_matrix(&id) else {
            return;
        };
        let reach = self.session_reach(&id, &mesh, world);
        let key = Key {
            entity: id,
            revision: mesh.revision(),
            world,
            selection: self.modeling.selection.clone(),
            reach,
            view: self.measuring_view(),
        };
        let session = &mut self.modeling.proportional;
        if session.shown.as_ref().is_some_and(|shown| shown.key == key) {
            return;
        }
        let field = match &session.field {
            Some(field) if field.matches(&mesh, world) => field.clone(),
            _ => Arc::new(Field::new(&mesh, world)),
        };
        let weights = core::weights(&mesh, &field, &key.selection, key.reach, key.view);
        // The rings depend on the selection, not on the setting: a new radius keeps them.
        let rings = match session.shown.take() {
            Some(shown)
                if shown.key.entity == key.entity
                    && shown.key.revision == key.revision
                    && shown.key.world == key.world
                    && shown.key.selection == key.selection =>
            {
                shown.rings
            }
            _ => Rings::of(&mesh, world, &key.selection),
        };
        session.field = Some(field);
        session.shown = Some(Shown {
            key,
            weights: weights.map(Arc::new),
            rings,
            vertices: mesh.data().vertices.len(),
        });
    }
    fn save_proportional(&mut self, ctx: &egui::Context) {
        if !self.modeling.proportional.unsaved || self.mesh_input_gesture_active() {
            return;
        }
        let held = ctx.input(|i| {
            i.pointer.any_down()
                || i.key_down(egui::Key::OpenBracket)
                || i.key_down(egui::Key::CloseBracket)
        });
        // A radius being typed is saved once its field lets go.
        if held || oxy_render::input::text_input_active(ctx) {
            return;
        }
        self.modeling.proportional.unsaved = false;
        if let Err(error) = self.preferences.save() {
            self.warn(format!("Não foi possível guardar a preferência: {error}"));
        }
    }
    /// The idle weights, when they are those of the current selection on `revision`.
    fn shown_for(&self, revision: u64) -> Option<&Shown> {
        self.modeling.proportional.shown.as_ref().filter(|shown| {
            shown.key.revision == revision
                && shown.key.selection == self.modeling.selection
                && Some(&shown.key.entity) == self.selected.as_ref()
        })
    }
    /// The segment of the status line with the switch on and no preview.
    pub(super) fn proportional_status(&self) -> Option<String> {
        if !self.modeling.proportional.on {
            return None;
        }
        if self.modeling.selection.mode == Mode::Object {
            return Some(format!("Proporcional ligada · {COMPONENT_MODES}"));
        }
        // The mesh being edited, a shape not yet converted included.
        let shown = self
            .modeling
            .source
            .as_ref()
            .filter(|(key, _)| Some(&key.id) == self.selected.as_ref())
            .and_then(|(_, mesh)| self.shown_for(mesh.revision()));
        Some(match (shown, self.explicit_radius()) {
            (Some(shown), _) => match &shown.weights {
                Ok(weights) => segment(
                    shown.key.reach.radius,
                    &reach_text(
                        weights,
                        shown.vertices,
                        shown.key.reach.connected,
                        Count::InReach,
                    ),
                ),
                Err(error) => format!("Proporcional · {}", error.trim_end_matches('.')),
            },
            (None, Some(radius)) => format!("Proporcional · raio {}", metres(radius)),
            (None, None) => "Proporcional ligada".to_owned(),
        })
    }
    /// The toolbar's switch and the arrow of its options, `names` as the other buttons.
    /// In Object mode the switch still works, ready for the component modes, but it is drawn
    /// greyed and its tip says where it counts.
    pub(super) fn proportional_controls(&mut self, ui: &mut egui::Ui, names: bool) {
        use crate::icons::{self, Icon};
        let object = self.modeling.selection.mode == Mode::Object;
        let tip = if object {
            format!("{TIP} Ela {COMPONENT_MODES}.")
        } else {
            TIP.to_owned()
        };
        let on = self.modeling.proportional.on;
        let (switch, options) = icons::split_button(
            ui,
            icons::Split {
                icon: Icon::Proportional,
                label: "Proporcional",
                tooltip: &tip,
                arrow: OPTIONS,
                selected: on,
                names,
                muted: object,
            },
        );
        if switch.clicked() {
            self.toggle_proportional();
        }
        // A popover with the board's 12-point margin, not a menu's narrow one.
        let frame = egui::Frame::menu(ui.style()).inner_margin(12);
        egui::Popup::menu(&options)
            .frame(frame)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.proportional_options(ui, true));
    }
    /// The width [`Self::proportional_controls`] takes, with the gap before it.
    pub(super) fn proportional_controls_width(ui: &mut egui::Ui, names: bool) -> f32 {
        ui.spacing().item_spacing.x + crate::icons::split_width(ui, "Proporcional", names)
    }
    /// The options: Raio, Forma and "Só a parte ligada", with what the wheel and the brackets
    /// do. `header` names them, as the popover of the arrow does.
    pub(super) fn proportional_options(&mut self, ui: &mut egui::Ui, header: bool) {
        use crate::widgets::{label_column, property_row_with, toggle};
        ui.set_min_width(280.);
        if header {
            // A popover as wide as the board's: the right-aligned key and the wrapped hint
            // would otherwise stretch it to the widest a popup may be.
            ui.set_max_width(POPOVER_WIDTH);
            // The menu style of the popup makes a field's box transparent and its padding
            // narrow; the Raio field reads as an input only with the usual look.
            let usual = ui.ctx().style();
            ui.style_mut().visuals.widgets = usual.visuals.widgets.clone();
            ui.spacing_mut().button_padding = usual.spacing.button_padding;
        }
        ui.spacing_mut().item_spacing.y = 8.;
        if header {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Edição proporcional")
                        .font(theme::medium(12.5))
                        .color(theme::TEXT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("O")
                            .font(egui::FontId::monospace(11.))
                            .color(theme::TEXT_MUTED),
                    );
                });
            });
        }
        let column = label_column(ui, &["Raio", "Só a parte ligada"]);
        let explicit = self.explicit_radius();
        // The radius shown is the one the next gesture uses: chosen, or worked out from the
        // selection. In Object mode or with nothing selected there is none to show yet.
        let shown = explicit.or_else(|| self.session_radius());
        let mut invalid = false;
        let typed = radius_field(ui, column, shown, explicit.is_some(), &mut invalid);
        if invalid {
            self.warn(RADIUS_RANGE);
        } else if let Some(radius) = typed {
            self.set_proportional_radius(radius);
        }
        ui.label(
            egui::RichText::new("Forma")
                .size(12.5)
                .color(theme::TEXT_MUTED),
        );
        let mut falloff = self.preferences.proportional_falloff;
        if falloff_choice(ui, &mut falloff) {
            self.set_proportional_falloff(falloff);
        }
        let mut connected = self.preferences.proportional_connected;
        property_row_with(ui, column, "Só a parte ligada", CONNECTED_TIP, |ui| {
            if toggle(ui, &mut connected, "Só a parte ligada").changed() {
                self.set_proportional_connected(connected);
            }
            ui.label(
                egui::RichText::new(if connected { "Ligado" } else { "Desligado" }).size(12.5),
            );
        });
        // Left-aligned: the popover's justified menu layout would stretch the spaces of a line
        // that ends early before the two keys kept together.
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            crate::widgets::hint(ui, &format!("{OPTIONS_HINT} {}", view_note("pronta")));
        });
    }
    /// The ring of the radius around each selected vertex (one at the middle past eight), and a
    /// dot on each vertex taken along, as strong as its weight. Dots behind the piece show
    /// faintly. A Transform in preview draws its own weights at the moving positions; with no
    /// preview, the idle weights of the current selection. The rings were placed with the
    /// weights, so a frame does no work over the whole selection.
    pub(super) fn draw_proportional(
        &mut self,
        ui: &egui::Ui,
        view: &SceneView,
        rect: Rect,
        mesh: &EditableMesh,
        world: Mat4,
    ) {
        let (weights, rings, reach, dragging, error, idle) = match &self.modeling.preview {
            Some(p) if p.transforms() && p.proportional.on => (
                p.proportional_arc().cloned(),
                p.proportional.rings.clone(),
                p.proportional.reach,
                p.drag.is_some(),
                p.error.is_some(),
                false,
            ),
            Some(_) => return,
            None => {
                if !self.modeling.proportional.on {
                    return;
                }
                let Some(shown) = self.shown_for(mesh.revision()) else {
                    return;
                };
                (
                    shown.weights.as_ref().ok().cloned(),
                    shown.rings.clone(),
                    shown.key.reach,
                    false,
                    false,
                    true,
                )
            }
        };
        let Some(rings) = rings else {
            return;
        };
        let color = if error {
            theme::WARNING
        } else if dragging {
            theme::ACCENT_BRIGHT
        } else {
            theme::ACCENT_BRIGHT.gamma_multiply(110. / 255.)
        };
        let stroke = egui::Stroke::new(if dragging || error { 1.5 } else { 1. }, color);
        let painter = ui.painter_at(rect);
        let right = self.camera.right();
        let largest = rect.size().length();
        let mut label = None;
        for &centre in &rings.centres {
            let Some(origin) = project(&self.camera, rect, centre) else {
                continue;
            };
            let Some(edge) = project(&self.camera, rect, centre + right * reach.radius) else {
                continue;
            };
            let radius = origin.distance(edge);
            // Larger than the view the ring says nothing: only its label shows.
            if radius <= largest {
                painter.circle_stroke(origin, radius, stroke);
                crate::icons::register_qa(
                    ui,
                    "Anel da edição proporcional",
                    Rect::from_center_size(origin, Vec2::splat(radius * 2.)),
                );
                label.get_or_insert((origin, radius * std::f32::consts::FRAC_1_SQRT_2));
            }
        }
        let gizmo = project(&self.camera, rect, rings.middle);
        // Without a ring the label is below the gizmo, as high as a ring's would be.
        if let Some((around, reach_out)) =
            label.or_else(|| gizmo.map(|g| (g + Vec2::new(0., 32.), 16.)))
        {
            let text = format!("raio {}", metres(reach.radius));
            let galley = painter.layout_no_wrap(
                text,
                egui::FontId::monospace(11.5),
                if error {
                    theme::WARNING
                } else {
                    theme::ACCENT_BRIGHT
                },
            );
            let size = galley.size() + Vec2::new(12., 4.);
            let ball = self.orientation_area(rect);
            let chip = label_place(rect, ball, around, reach_out, size);
            painter.rect(
                chip,
                4.,
                theme::BG_PANEL,
                egui::Stroke::new(1., theme::BORDER),
                egui::StrokeKind::Inside,
            );
            painter.galley(chip.min + Vec2::new(6., 2.), galley, theme::ACCENT_BRIGHT);
            crate::icons::register_qa(ui, "Raio da edição proporcional", chip);
        }
        let Some(weights) = weights.filter(|w| w.affected() <= DOT_BUDGET) else {
            return;
        };
        let dots: Vec<Option<(Vec3, Pos2)>> = weights
            .iter()
            .map(|(id, _)| {
                let point = world.transform_point3(mesh.position(id)?);
                let pixel = project(&self.camera, rect, point).filter(|p| rect.contains(*p))?;
                Some((point, pixel))
            })
            .collect();
        let tested = !self.modeling.selection.through && view.scene.kind == SceneKind::ThreeD;
        let size = [rect.width().max(1.) as u32, rect.height().max(1.) as u32];
        let camera = self.camera.matrix(size);
        let history = (self.history.last_command_id(), self.history.undo_len());
        let cached = self
            .modeling
            .proportional
            .seen
            .as_ref()
            .is_some_and(|seen| {
                Arc::ptr_eq(&seen.weights, &weights)
                    && seen.camera == camera
                    && seen.rect == rect
                    && seen.history == history
            });
        let fresh;
        let sights: &[Sight] = if !tested {
            fresh = vec![Sight::Seen; dots.len()];
            &fresh
        } else if !idle && (weights.affected() <= SEEN_RAYS || !cached) {
            // A drag tests the moving dots while it can afford it; past that it keeps what
            // the press saw, or, with weights of its own, claims nothing.
            fresh = sights(&self.camera, rect, view, &dots, SEEN_RAYS);
            &fresh
        } else if cached {
            &self.modeling.proportional.seen.as_ref().unwrap().sights
        } else {
            fresh = sights(&self.camera, rect, view, &dots, DOT_BUDGET);
            self.modeling.proportional.seen = Some(Seen {
                weights: weights.clone(),
                camera,
                rect,
                history,
                sights: fresh.clone(),
            });
            &fresh
        };
        for (((_, weight), dot), sight) in weights.iter().zip(&dots).zip(sights) {
            let Some((_, pixel)) = dot else {
                continue;
            };
            let strength = if *sight == Sight::Seen { 1. } else { BEHIND };
            // Bigger than the vertex markers under them, and never so faint that a light
            // weight vanishes on the piece; a dark rim parts the blue from a light fill.
            let alpha = (DOT_ALPHA_FLOOR + (255. - DOT_ALPHA_FLOOR) * weight) / 255. * strength;
            painter.circle(
                *pixel,
                DOT_RADIUS,
                DOT.gamma_multiply(alpha),
                egui::Stroke::new(1., theme::BG_PANEL.gamma_multiply(0.6 * strength)),
            );
        }
    }
}

/// Whether each dot (its world point and pixel; `None` off the view) is in sight from `camera`
/// or behind geometry of `view`. Past `rays` dots in the view none is tested: each is
/// [`Sight::Untested`], drawn faint, rather than claimed in sight.
fn sights(
    camera: &CameraState,
    rect: Rect,
    view: &SceneView,
    dots: &[Option<(Vec3, Pos2)>],
    rays: usize,
) -> Vec<Sight> {
    if dots.iter().flatten().count() > rays {
        return vec![Sight::Untested; dots.len()];
    }
    let picker = ScenePicker::from_view(view);
    let size = [rect.width().max(1.) as u32, rect.height().max(1.) as u32];
    dots.iter()
        .map(|dot| {
            let Some((point, pixel)) = dot else {
                return Sight::Untested;
            };
            let (origin, direction) =
                camera.ray(size, [pixel.x - rect.min.x, pixel.y - rect.min.y]);
            let depth = (*point - origin).dot(direction);
            let behind = picker
                .ray(origin, direction)
                .is_some_and(|hit| hit.distance < depth - camera.ray_tolerance(depth));
            if behind { Sight::Behind } else { Sight::Seen }
        })
        .collect()
}

/// The size of a check mark at the left of a menu entry.
const MENU_MARK: f32 = 12.;
/// Where the names of the Malha menu start, and the middle of the column before them: the
/// same as an entry with an icon (`icons::button`), so the check mark sits where its icon does.
const MENU_TEXT: f32 = 26.;
const MENU_MARK_CENTRE: f32 = 13.;

/// Moves every entry of the menu `ui` builds past the column of [`menu_entry`]'s check mark,
/// so all the names start at one left edge whether the mark shows or not.
pub(super) fn indent_menu(ui: &mut egui::Ui) {
    ui.spacing_mut().button_padding.x = MENU_TEXT;
}

/// "Edição proporcional" in the Malha menu: a check mark at the left while the switch is on,
/// in the column [`indent_menu`] keeps free, and the key at the right, as the menu's other
/// entries. Checked, it is white on the selection's blue.
pub(super) fn menu_entry(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let (text, key) = if on {
        (
            egui::RichText::new("Edição proporcional").color(egui::Color32::WHITE),
            egui::RichText::new("O").color(MENU_KEY_ON),
        )
    } else {
        (
            egui::RichText::new("Edição proporcional"),
            egui::RichText::new("O"),
        )
    };
    let response = ui.add(egui::Button::selectable(on, text).shortcut_text(key));
    if on {
        // In the column before the name; with no room for one (no indent), over its start.
        let centre = MENU_MARK_CENTRE.min(ui.spacing().button_padding.x / 2.);
        let rect = Rect::from_center_size(
            egui::pos2(response.rect.left() + centre, response.rect.center().y),
            Vec2::splat(MENU_MARK),
        );
        crate::icons::paint(ui, rect, crate::icons::Icon::Check, egui::Color32::WHITE);
    }
    response
}
/// The key of a checked menu entry, a light blue that still reads as secondary.
const MENU_KEY_ON: egui::Color32 = egui::Color32::from_rgb(200, 214, 234);

/// The Raio row of the options. `shown` is the radius the next gesture uses, `None` when none
/// can be worked out yet: the field is then empty, with "automático" in it, and a number typed
/// there becomes the chosen radius. Answers a radius the person set.
fn radius_field(
    ui: &mut egui::Ui,
    column: f32,
    shown: Option<f32>,
    explicit: bool,
    invalid: &mut bool,
) -> Option<f32> {
    let mut typed = None;
    crate::widgets::property_row_with(
        ui,
        column,
        "Raio",
        "Até onde os pontos em volta acompanham, em metros do mundo.",
        |ui| {
            ui.spacing_mut().interact_size.x = 76.;
            let limits = MIN_RADIUS..=MAX_RADIUS;
            if let Some(mut radius) = shown {
                let response = super::numeric::metres(ui, "", &mut radius, 0.01, limits, invalid);
                if response.changed() {
                    typed = Some(radius);
                }
            } else {
                let field =
                    super::numeric::blank(ui, "proportional_radius", "automático", limits, invalid);
                field.response.on_hover_text(AUTOMATIC_TIP);
                typed = field.inner;
            }
            if !explicit && shown.is_some() {
                ui.label(
                    egui::RichText::new("automático")
                        .size(12.)
                        .color(theme::TEXT_MUTED),
                )
                .on_hover_text(AUTOMATIC_TIP);
            }
        },
    );
    typed
}

/// The three shapes side by side, each with its curve and its name. Answers whether the
/// choice changed.
fn falloff_choice(ui: &mut egui::Ui, current: &mut Falloff) -> bool {
    let gap = 4.;
    let width = ((ui.available_width() - 2. * gap) / 3.).max(48.);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (falloff, icon, name, tip) in SHAPES {
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 44.), Sense::click());
            crate::icons::register_qa(ui, name, rect);
            let active = *current == falloff;
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    ui.is_enabled(),
                    active,
                    name,
                )
            });
            if active {
                ui.painter().rect_filled(rect, 4., theme::BG_HEADER);
            } else if response.hovered() && ui.is_enabled() {
                ui.painter().rect_filled(rect, 4., theme::BG_RAISED);
            }
            let ink = if active {
                egui::Color32::WHITE
            } else {
                theme::VIEW_SHORTCUT
            };
            let glyph = Rect::from_center_size(
                egui::pos2(rect.center().x, rect.top() + 14.),
                Vec2::new(40., 20.),
            );
            crate::icons::paint(ui, glyph, icon, ink);
            ui.painter().text(
                egui::pos2(rect.center().x, rect.bottom() - 9.),
                egui::Align2::CENTER_CENTER,
                name,
                egui::FontId::proportional(12.),
                ink,
            );
            if response.on_hover_text(tip).clicked() && !active {
                *current = falloff;
                changed = true;
            }
        }
    });
    changed
}

impl Editor {
    /// After a release, Enter or the end of an edit with an error: a proportional Transform
    /// keeps its last valid values. Answers whether it did, and the preview then shows them.
    pub(super) fn keep_last_valid_transform(&mut self) -> Option<&'static str> {
        let said = self.modeling.preview.as_mut()?.revert_to_last_valid()?;
        self.update_mesh_preview();
        self.modeling
            .preview
            .as_ref()
            .is_some_and(|p| p.error.is_none())
            .then_some(said)
    }
}

/// What the native QA reads of the edição proporcional.
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct QaProportional {
    pub on: bool,
    /// The radius of the Transform in preview, else the one of the idle weights of the current
    /// selection, else the chosen one.
    pub radius: Option<f32>,
    /// The radius was chosen, by a field, the wheel or the brackets.
    pub explicit: bool,
    pub connected: bool,
    /// The vertices taken along and their weights: the preview's, else the idle ones.
    pub weights: Option<Vec<(oxy_core::geometry::ComponentId, f32)>>,
    /// A Transform with the switch on is in preview, and being dragged.
    pub previewing: bool,
    pub dragging: bool,
    pub error: Option<String>,
    /// The idle dots last tested for sight: in sight, and behind the piece or not tested.
    pub seen: usize,
    pub behind: usize,
    /// The ready view the preview measures in.
    pub view: Option<&'static str>,
}
#[cfg(test)]
impl Editor {
    pub(crate) fn qa_proportional(&self) -> QaProportional {
        let preview = self
            .modeling
            .preview
            .as_ref()
            .filter(|p| p.transforms() && p.proportional.on);
        let shown = self
            .modeling
            .source
            .as_ref()
            .filter(|(key, _)| Some(&key.id) == self.selected.as_ref())
            .and_then(|(_, mesh)| self.shown_for(mesh.revision()));
        let list = |weights: &Weights| weights.iter().collect::<Vec<_>>();
        let (radius, weights) = match (preview, shown) {
            (Some(p), _) => (
                Some(p.proportional.reach.radius),
                p.proportional_weights().map(list),
            ),
            (None, Some(shown)) => (
                Some(shown.key.reach.radius),
                shown.weights.as_ref().ok().map(|w| list(w)),
            ),
            (None, None) => (self.explicit_radius(), None),
        };
        let sights = self
            .modeling
            .proportional
            .seen
            .as_ref()
            .map_or(&[][..], |seen| &seen.sights[..]);
        let seen = sights.iter().filter(|s| **s == Sight::Seen).count();
        QaProportional {
            on: self.modeling.proportional.on,
            radius,
            explicit: self.explicit_radius().is_some(),
            connected: self.preferences.proportional_connected,
            weights,
            previewing: preview.is_some(),
            dragging: preview.is_some_and(|p| p.drag.is_some()),
            error: preview.and_then(|p| p.error.clone()),
            seen,
            behind: sights.len() - seen,
            view: preview.and_then(|p| p.proportional.view_name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1 m plate of 8 by 8 quads, its vertices 0,125 m apart.
    fn grid() -> EditableMesh {
        let parameters = primitives::Parameters {
            plane_divisions: [8, 8],
            ..Default::default()
        };
        primitives::generate(Primitive::Plane, 8, parameters).unwrap()
    }
    /// A Transform of `operation` on `source` with `ids` of `mode` selected, armed as the
    /// editor arms it, with the switch `on` at `radius`.
    fn transform(
        source: EditableMesh,
        mode: Mode,
        ids: Vec<u32>,
        tool: Gizmo,
        on: bool,
        radius: f32,
    ) -> Preview {
        let selection = Components {
            mode,
            ids,
            through: false,
        };
        let vertices = selection.vertices(&source);
        let center = vertices
            .iter()
            .filter_map(|id| source.position(*id))
            .sum::<Vec3>()
            / vertices.len().max(1) as f32;
        let mut p = Preview {
            center,
            ..Preview::sample(source, selection, Operation::Transform(tool))
        };
        p.set_proportional(
            on,
            Reach {
                radius,
                ..Gesture::off().reach
            },
        );
        p
    }
    fn centre_vertex(mesh: &EditableMesh) -> u32 {
        mesh.data()
            .vertices
            .iter()
            .min_by(|a, b| {
                Vec3::from(a.position)
                    .length()
                    .total_cmp(&Vec3::from(b.position).length())
            })
            .unwrap()
            .id
    }

    #[test]
    fn nothing_in_reach_moves_bit_for_bit_as_the_plain_transform() {
        let cube = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
        let face = cube.data().faces[0].id;
        let world = Mat4::from_scale_rotation_translation(
            Vec3::new(-2., 3., 0.75),
            glam::Quat::from_rotation_z(0.7),
            Vec3::new(4., -2., 1.),
        );
        let cases = [
            (Gizmo::Move, [0.3, -0.2, 0.7]),
            (Gizmo::Rotate, [20., 35., -70.]),
            (Gizmo::Scale, [0.1, 0.1, 0.1]),
            (Gizmo::Scale, [0.3, 0.3, 0.3]),
            (Gizmo::Scale, [3.7, 3.7, 3.7]),
            (Gizmo::Scale, [0.3, 3.7, 0.1]),
        ];
        for (tool, values) in cases {
            for global in [false, true] {
                let run = |on| {
                    let mut p = transform(cube.clone(), Mode::Face, vec![face], tool, on, 0.01);
                    p.world = world;
                    p.global = global;
                    p.set_proportional(!on, p.proportional.reach);
                    p.set_proportional(on, p.proportional.reach);
                    p.values = values;
                    if on {
                        assert_eq!(p.proportional_weights().unwrap().affected(), 0);
                    }
                    p.transform_mesh(tool).unwrap()
                };
                let (plain, weighted) = (run(false), run(true));
                for (a, b) in plain.data().vertices.iter().zip(&weighted.data().vertices) {
                    assert_eq!(
                        a.position.map(f32::to_bits),
                        b.position.map(f32::to_bits),
                        "{values:?} global {global}"
                    );
                }
                assert_eq!(plain.data().faces, weighted.data().faces);
            }
        }
    }

    #[test]
    fn a_proportional_move_takes_the_neighbours_along_by_their_weight() {
        let source = grid();
        let id = centre_vertex(&source);
        let mut p = transform(
            source.clone(),
            Mode::Vertex,
            vec![id],
            Gizmo::Move,
            true,
            0.3,
        );
        p.values = [0., 1., 0.];
        let moved = p.transform_mesh(Gizmo::Move).unwrap();
        let weights = p.proportional_weights().unwrap();
        assert!(weights.affected() > 0);
        assert_eq!(
            moved.position(id).unwrap().y,
            source.position(id).unwrap().y + 1.
        );
        for (vertex, weight) in weights.iter() {
            let rise = moved.position(vertex).unwrap().y - source.position(vertex).unwrap().y;
            assert!((rise - weight).abs() < 1e-5 && rise < 1., "{rise} {weight}");
        }
        // The undo step keeps its name: the setting shows on the card instead.
        assert_eq!(p.title(), "Mover componentes");
        let note = p.proportional_note().unwrap();
        assert_eq!(
            note,
            format!(
                "Proporcional · raio 0,30 m · moveu também {} pontos",
                weights.affected()
            )
        );
    }

    #[test]
    fn the_history_labels_do_not_change_with_the_switch() {
        let source = grid();
        let id = centre_vertex(&source);
        for (tool, title) in [
            (Gizmo::Move, "Mover componentes"),
            (Gizmo::Rotate, "Girar componentes"),
            (Gizmo::Scale, "Escalar componentes"),
        ] {
            for on in [false, true] {
                let p = transform(source.clone(), Mode::Vertex, vec![id], tool, on, 0.3);
                assert_eq!(p.title(), title);
            }
        }
    }

    #[test]
    fn a_release_on_an_error_keeps_the_last_valid_values() {
        let source = grid();
        let id = centre_vertex(&source);
        let mut p = transform(source, Mode::Vertex, vec![id], Gizmo::Scale, true, 0.3);
        p.values = [1.5, 1.5, 1.5];
        let valid = p.transform_mesh(Gizmo::Scale);
        assert!(valid.is_ok());
        p.note_transform(&valid);
        // A factor at or below zero is refused with the core's own text.
        p.values = [-1., 1.5, 1.5];
        let refused = p.transform_mesh(Gizmo::Scale);
        let error = refused.as_ref().unwrap_err().clone();
        assert!(error.contains("maior que zero"), "{error}");
        p.note_transform(&refused);
        p.error = Some(error);
        assert_eq!(p.revert_to_last_valid(), Some(KEPT_LAST_SCALE));
        assert_eq!(p.values, [1.5, 1.5, 1.5]);
        assert!(p.error.is_none() && p.previous[0].is_nan());
        assert!(p.transform_mesh(Gizmo::Scale).is_ok());
        // Nothing to go back to: the release cancels, as without the switch.
        p.error = Some("Recusada.".into());
        assert_eq!(p.revert_to_last_valid(), None);
        let mut plain = transform(grid(), Mode::Vertex, vec![id], Gizmo::Move, false, 0.3);
        let ok = plain.transform_mesh(Gizmo::Move);
        plain.note_transform(&ok);
        plain.values = [5., 0., 0.];
        plain.error = Some("Recusada.".into());
        assert_eq!(plain.revert_to_last_valid(), None);
    }

    /// A vertex of the middle of a 1 m square of 8 by 8 quads.
    fn middle_vertex(mesh: &EditableMesh) -> u32 {
        mesh.data()
            .vertices
            .iter()
            .find(|v| (Vec3::from(v.position) - Vec3::new(0.125, 0., 0.125)).length() < 1e-5)
            .unwrap()
            .id
    }
    /// A move of 0,2 m along X that a radius of 0,6 m spreads, and a radius small enough to
    /// make the faces next to the vertex cross.
    fn crossing_move() -> Preview {
        let source = grid();
        let id = middle_vertex(&source);
        let mut p = transform(source, Mode::Vertex, vec![id], Gizmo::Move, true, 0.6);
        p.values = [0.2, 0., 0.];
        let valid = p.transform_mesh(Gizmo::Move);
        assert!(valid.is_ok());
        p.note_transform(&valid);
        p
    }

    #[test]
    fn a_release_after_the_radius_made_a_face_cross_keeps_the_last_valid_radius() {
        // The wheel, [ ] or the options changed the radius mid-drag, the values did not.
        let mut p = crossing_move();
        let wide = p.proportional.reach;
        p.set_proportional(
            true,
            Reach {
                radius: 0.01,
                ..wide
            },
        );
        let crossed = p.transform_mesh(Gizmo::Move);
        let error = crossed.as_ref().unwrap_err().clone();
        p.note_transform(&crossed);
        p.error = Some(error.clone());
        // The status promises a keep only because the release really keeps something.
        assert_eq!(
            p.proportional_hint().unwrap(),
            format!(
                "{} · soltar mantém a última posição válida",
                error.trim_end_matches('.')
            )
        );
        assert_eq!(p.revert_to_last_valid(), Some(KEPT_LAST));
        assert_eq!(p.values, [0.2, 0., 0.]);
        assert_eq!(p.proportional.reach, wide);
        assert!(p.transform_mesh(Gizmo::Move).is_ok());
    }

    #[test]
    fn a_release_after_o_turned_the_switch_off_keeps_the_last_valid_setting() {
        let mut p = crossing_move();
        let reach = p.proportional.reach;
        // Without the switch the move of one vertex crosses the faces around it.
        p.values = [0.3, 0., 0.];
        p.set_proportional(false, reach);
        let error = p.transform_mesh(Gizmo::Move).unwrap_err();
        p.error = Some(error);
        assert_eq!(p.revert_to_last_valid(), Some(KEPT_LAST));
        assert!(p.proportional.on);
        assert_eq!(p.values, [0.2, 0., 0.]);
    }

    #[test]
    fn nothing_to_go_back_to_promises_no_keep() {
        let mut p = crossing_move();
        // The same setting as the last valid one, yet refused (a stale field, say).
        p.error = Some("Recusada.".into());
        assert_eq!(p.proportional_hint().unwrap(), "Recusada");
        assert_eq!(p.revert_to_last_valid(), None);
    }

    #[test]
    fn a_positive_scale_that_crosses_a_face_keeps_the_position_not_the_scale_text() {
        let source = grid();
        let id = middle_vertex(&source);
        let mut p = transform(source, Mode::Vertex, vec![id], Gizmo::Scale, true, 0.3);
        p.center = Vec3::ZERO;
        p.values = [1.2, 1., 1.];
        let valid = p.transform_mesh(Gizmo::Scale);
        assert!(valid.is_ok());
        p.note_transform(&valid);
        p.values = [3., 1., 1.];
        p.error = Some("O contorno de uma face cruza ou toca a si mesmo.".into());
        assert_eq!(p.revert_to_last_valid(), Some(KEPT_LAST));
        assert_eq!(p.values, [1.2, 1., 1.]);
        // A factor at zero is the core's refusal of the scale itself.
        p.values = [0., 1., 1.];
        p.error = Some("maior que zero".into());
        assert_eq!(p.revert_to_last_valid(), Some(KEPT_LAST_SCALE));
    }

    #[test]
    fn the_rings_are_placed_with_the_weights_not_per_frame() {
        let source = grid();
        let id = centre_vertex(&source);
        let p = transform(
            source.clone(),
            Mode::Vertex,
            vec![id],
            Gizmo::Move,
            true,
            0.3,
        );
        let rings = p.proportional.rings.clone().unwrap();
        assert_eq!(rings.centres, vec![source.position(id).unwrap()]);
        // Past eight vertices, one ring at their middle.
        let face = source.data().faces.iter().map(|f| f.id).take(4).collect();
        let q = transform(source.clone(), Mode::Face, face, Gizmo::Move, true, 0.3);
        let rings = q.proportional.rings.clone().unwrap();
        assert_eq!(rings.centres, vec![rings.middle]);
        // A new radius keeps them; the switch off computes none.
        let mut r = p.clone();
        r.set_proportional(
            true,
            Reach {
                radius: 0.5,
                ..r.proportional.reach
            },
        );
        assert_eq!(r.proportional.rings, p.proportional.rings);
        let off = transform(source, Mode::Vertex, vec![id], Gizmo::Move, false, 0.3);
        assert!(off.proportional.rings.is_none());
    }

    #[test]
    fn folds_the_preview_makes_around_the_selection_go_on_the_card() {
        let source = grid();
        let id = centre_vertex(&source);
        let mut p = transform(source, Mode::Vertex, vec![id], Gizmo::Move, true, 0.3);
        p.values = [0., 0.2, 0.];
        let lifted = p.transform_mesh(Gizmo::Move);
        p.note_transform(&lifted);
        let folds = lifted.unwrap().prepared().folded.len();
        assert!(folds > 1, "{folds}");
        assert_eq!(
            p.folds_note().unwrap(),
            format!(
                "{folds} faces em volta ficaram dobradas; selecione-as e use Shift+D se quiser \
                 trocar a diagonal."
            )
        );
        // Kept in the plane, nothing folds.
        p.values = [0.05, 0., 0.];
        let flat = p.transform_mesh(Gizmo::Move);
        p.note_transform(&flat);
        assert!(p.folds_note().is_none());
    }

    #[test]
    fn dots_behind_the_piece_past_the_frame_budget_are_never_drawn_as_seen() {
        use oxy_core::document::{Entity, Scene};
        let parameters = primitives::Parameters {
            latitude: 48,
            ..Default::default()
        };
        let sphere = primitives::generate(Primitive::Sphere, 96, parameters).unwrap();
        let mut scene = Scene::new("Teste", SceneKind::ThreeD);
        let mut entity = Entity::new("Esfera", None);
        entity.mesh = Some(sphere.clone());
        scene.entities.push(entity);
        let mut camera = CameraState::for_scene(&scene);
        camera.target = Vec3::ZERO;
        camera.distance = 3.;
        let rect = Rect::from_min_size(Pos2::new(40., 30.), Vec2::new(800., 600.));
        let towards = camera.eye().normalize();
        // The far side of the sphere, well inside its outline.
        let dots: Vec<Option<(Vec3, Pos2)>> = sphere
            .data()
            .vertices
            .iter()
            .map(|v| Vec3::from(v.position))
            .filter(|p| p.normalize_or_zero().dot(towards) < -0.3)
            .map(|p| project(&camera, rect, p).map(|pixel| (p, pixel)))
            .collect();
        let shown = dots.iter().flatten().count();
        assert!(shown > SEEN_RAYS && shown <= DOT_BUDGET, "{shown}");
        let view = SceneView::new(&scene);
        // A drag over its budget tests none, and claims none in sight.
        let drag = sights(&camera, rect, &view, &dots, SEEN_RAYS);
        assert!(drag.iter().all(|s| *s == Sight::Untested));
        // Without a drag all of them are tested once, and all are behind.
        let idle = sights(&camera, rect, &view, &dots, DOT_BUDGET);
        let seen = idle.iter().filter(|s| **s == Sight::Seen).count();
        assert_eq!(seen, 0);
        // The near side is in sight.
        let near: Vec<Option<(Vec3, Pos2)>> = sphere
            .data()
            .vertices
            .iter()
            .map(|v| Vec3::from(v.position))
            .filter(|p| p.normalize_or_zero().dot(towards) > 0.3)
            .map(|p| project(&camera, rect, p).map(|pixel| (p, pixel)))
            .collect();
        let near = sights(&camera, rect, &view, &near, DOT_BUDGET);
        assert!(near.iter().all(|s| *s == Sight::Seen));
    }

    #[test]
    fn the_gesture_title_and_hint_follow_the_board() {
        let source = grid();
        let id = centre_vertex(&source);
        let mut p = transform(
            source.clone(),
            Mode::Vertex,
            vec![id],
            Gizmo::Move,
            true,
            0.3,
        );
        assert_eq!(
            p.proportional_title().unwrap(),
            "Movendo vértice · proporcional"
        );
        let count = p.proportional_weights().unwrap().affected();
        p.drag = Some(Drag {
            axis: None,
            start: Pos2::ZERO,
            direction: Vec2::X,
            base: [0.; 3],
            plane_origin: Vec3::ZERO,
            plane_normal: Vec3::Y,
            world_axis: Vec3::X,
            start_world: Vec3::ZERO,
        });
        assert_eq!(
            p.proportional_hint().unwrap(),
            format!(
                "raio 0,30 m · {count} pontos acompanham · roda do mouse muda o raio · Esc cancela"
            )
        );
        let faces = source.data().faces.iter().map(|f| f.id).take(3).collect();
        let q = transform(source, Mode::Face, faces, Gizmo::Rotate, true, 0.1);
        assert_eq!(
            q.proportional_title().unwrap(),
            "Girando 3 faces · proporcional"
        );
        let mut plain = q.clone();
        plain.set_proportional(false, plain.proportional.reach);
        assert!(plain.proportional_title().is_none());
    }

    /// The texts and the filled rectangles one frame of `ui` paints.
    fn frame(
        ctx: &egui::Context,
        mut ui: impl FnMut(&mut egui::Ui),
    ) -> (Vec<String>, Vec<(Rect, egui::Color32)>) {
        let mut result = (Vec::new(), Vec::new());
        for _ in 0..2 {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |inner| ui(inner));
            });
            result = (Vec::new(), Vec::new());
            for shape in &output.shapes {
                match &shape.shape {
                    egui::Shape::Text(text) => result.0.push(text.galley.text().to_owned()),
                    egui::Shape::Rect(rect) if rect.fill != egui::Color32::TRANSPARENT => {
                        result.1.push((rect.rect, rect.fill))
                    }
                    _ => {}
                }
            }
        }
        result
    }

    #[test]
    fn the_switch_and_its_arrow_are_one_lit_control() {
        use crate::icons::{Icon, Split, split_button, split_width};
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        for (selected, muted) in [(true, false), (false, true)] {
            let mut halves = None;
            let mut width = 0.;
            let (_, fills) = frame(&ctx, |ui| {
                width = split_width(ui, "Proporcional", true);
                halves = Some(split_button(
                    ui,
                    Split {
                        icon: Icon::Proportional,
                        label: "Proporcional",
                        tooltip: TIP,
                        arrow: OPTIONS,
                        selected,
                        names: true,
                        muted,
                    },
                ));
            });
            let (switch, arrow) = halves.unwrap();
            assert_eq!(switch.rect.right(), arrow.rect.left(), "no gap");
            assert_eq!(switch.rect.height(), crate::theme::CONTROL_HEIGHT);
            assert_eq!(arrow.rect.height(), crate::theme::CONTROL_HEIGHT);
            assert!((switch.rect.width() + arrow.rect.width() - width).abs() < 1e-3);
            if selected {
                let fill = |r: Rect| fills.iter().find(|(f, _)| *f == r).map(|(_, c)| *c);
                assert!(fill(switch.rect).is_some(), "{fills:?}");
                assert_eq!(fill(switch.rect), fill(arrow.rect), "lit together");
            }
        }
    }

    #[test]
    fn a_card_edit_passes_on_only_what_it_changed() {
        let applied = Reach {
            radius: 0.3,
            falloff: Falloff::Smooth,
            connected: true,
        };
        // A new radius on the card of a Suave move does not turn a later Pontuda back.
        assert_eq!(
            changed_parts(
                applied,
                Reach {
                    radius: 0.36,
                    ..applied
                }
            ),
            (Some(0.36), None, None)
        );
        assert_eq!(
            changed_parts(
                applied,
                Reach {
                    falloff: Falloff::Round,
                    connected: false,
                    ..applied
                }
            ),
            (None, Some(Falloff::Round), Some(false))
        );
        assert_eq!(changed_parts(applied, applied), (None, None, None));
    }

    #[test]
    fn the_malha_entry_is_a_checked_item_with_its_key() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let (texts, _) = frame(&ctx, |ui| {
            menu_entry(ui, true);
        });
        assert!(
            texts.iter().any(|t| t == "Edição proporcional"),
            "{texts:?}"
        );
        assert!(texts.iter().any(|t| t == "O"), "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains("(O)")), "{texts:?}");
    }

    #[test]
    fn the_options_show_no_radius_until_one_can_be_worked_out() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let run = |shown: Option<f32>, explicit: bool| {
            frame(&ctx, |ui| {
                let mut invalid = false;
                radius_field(ui, 80., shown, explicit, &mut invalid);
            })
            .0
        };
        // Object mode or nothing selected: no number, only "automático" in the field.
        let none = run(None, false);
        assert!(none.iter().any(|t| t == "automático"), "{none:?}");
        assert!(!none.iter().any(|t| t.contains(',')), "{none:?}");
        // Worked out from the selection, with the comma and the unit, and said automatic.
        let derived = run(Some(0.25), false);
        assert!(derived.iter().any(|t| t == "0,25 m"), "{derived:?}");
        assert!(derived.iter().any(|t| t == "automático"), "{derived:?}");
        let chosen = run(Some(0.576), true);
        assert!(chosen.iter().any(|t| t == "0,58 m"), "{chosen:?}");
        assert!(!chosen.iter().any(|t| t == "automático"), "{chosen:?}");
    }

    #[test]
    fn brackets_amend_a_proportional_transform_only_with_the_same_selection() {
        let source = grid();
        let id = centre_vertex(&source);
        let last = transform(
            source.clone(),
            Mode::Vertex,
            vec![id],
            Gizmo::Move,
            true,
            0.3,
        );
        assert!(last.amends_with_brackets(&last.selection));
        // Another selection, or a plain move, leaves the operation as it was applied.
        let other = Components {
            ids: vec![id, id + 1],
            ..last.selection.clone()
        };
        assert!(!last.amends_with_brackets(&other));
        let plain = transform(source, Mode::Vertex, vec![id], Gizmo::Move, false, 0.3);
        assert!(!plain.amends_with_brackets(&plain.selection));
        let mut adjusted = last.clone();
        let reach = Reach {
            radius: stepped(last.proportional.reach.radius, 1.),
            ..last.proportional.reach
        };
        adjusted.set_proportional(true, reach);
        assert!((adjusted.proportional.reach.radius - 0.36).abs() < 1e-6);
        assert!(
            adjusted.proportional_weights().unwrap().affected()
                >= last.proportional_weights().unwrap().affected()
        );
    }

    #[test]
    fn the_wheel_and_the_brackets_step_by_a_fifth_within_the_limits() {
        assert!((stepped(0.4, 1.) - 0.48).abs() < 1e-6);
        assert!((stepped(0.48, -1.) - 0.4).abs() < 1e-6);
        assert!((stepped(0.4, 2.) - 0.576).abs() < 1e-5);
        // A touchpad gives fractions of a notch.
        assert!((stepped(0.4, 0.5) - 0.4 * 1.2f32.sqrt()).abs() < 1e-6);
        assert_eq!(stepped(90., 3.), MAX_RADIUS);
        assert_eq!(stepped(0.011, -3.), MIN_RADIUS);
        assert_eq!(stepped(0.4, f32::NAN), 0.4);
        // The wheel is taken out of the input, notches counted as the navigation counts them.
        let wheel = |unit, y| egui::Event::MouseWheel {
            unit,
            delta: Vec2::new(0., y),
            modifiers: egui::Modifiers::NONE,
        };
        let mut input = egui::RawInput {
            events: vec![
                wheel(egui::MouseWheelUnit::Line, 1.),
                egui::Event::PointerMoved(Pos2::new(3., 4.)),
                wheel(egui::MouseWheelUnit::Point, 20.),
            ],
            ..Default::default()
        };
        let steps = take_wheel(&mut input, 2.);
        assert!((steps - 2.).abs() < 1e-6, "{steps}");
        assert_eq!(input.events.len(), 1);
        assert_eq!(
            super::super::super::navigation::wheel_steps(
                egui::MouseWheelUnit::Point,
                Vec2::new(0., -40.),
                1.
            ),
            -1.
        );
    }

    /// What a key press asks with the switch `on`; `held` looks at its first repeat.
    fn key(
        key: egui::Key,
        modifiers: egui::Modifiers,
        on: bool,
        held: bool,
    ) -> Option<ProportionalKey> {
        let ctx = egui::Context::default();
        let mut result = None;
        for repeat in [false, true].into_iter().take(1 + usize::from(held)) {
            let input = egui::RawInput {
                modifiers,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                result = Some(ctx.input(|i| proportional_key(i, on)))
            });
        }
        result.unwrap()
    }

    #[test]
    fn o_toggles_once_per_press_and_the_brackets_need_the_switch() {
        use egui::{Key, Modifiers};
        for on in [false, true] {
            assert_eq!(
                key(Key::O, Modifiers::NONE, on, false),
                Some(ProportionalKey::Toggle)
            );
            // Held down, the switch must not flicker; with a modifier O is something else.
            assert_eq!(key(Key::O, Modifiers::NONE, on, true), None);
            for modifiers in [Modifiers::SHIFT, Modifiers::CTRL, Modifiers::ALT] {
                assert_eq!(key(Key::O, modifiers, on, false), None);
            }
        }
        let larger = Some(ProportionalKey::Radius { larger: true });
        assert_eq!(key(Key::CloseBracket, Modifiers::NONE, true, false), larger);
        assert_eq!(key(Key::CloseBracket, Modifiers::NONE, true, true), larger);
        assert_eq!(
            key(
                Key::OpenBracket,
                Modifiers::CTRL | Modifiers::ALT,
                true,
                false
            ),
            Some(ProportionalKey::Radius { larger: false })
        );
        assert_eq!(key(Key::CloseBracket, Modifiers::NONE, false, false), None);
        assert_eq!(key(Key::CloseBracket, Modifiers::SHIFT, true, false), None);
    }

    #[test]
    fn the_automatic_radius_is_a_quarter_of_the_largest_world_side() {
        let plate = grid();
        assert_eq!(automatic_radius(&plate, Mat4::IDENTITY), 0.25);
        let scaled = Mat4::from_scale(Vec3::new(4., 1., 2.));
        assert_eq!(automatic_radius(&plate, scaled), 1.);
        // Within the limits, whatever the size of the piece.
        assert_eq!(
            automatic_radius(&plate, Mat4::from_scale(Vec3::splat(1000.))),
            MAX_RADIUS
        );
        assert_eq!(
            automatic_radius(&plate, Mat4::from_scale(Vec3::splat(0.001))),
            MIN_RADIUS
        );
        // Automatic until the person chooses one; then the same on every piece.
        let mut preferences = super::super::super::preferences::Preferences::default();
        let automatic = |world| move || automatic_radius(&grid(), world);
        assert_eq!(
            reach_for(&preferences, automatic(Mat4::IDENTITY)).radius,
            0.25
        );
        assert_eq!(reach_for(&preferences, automatic(scaled)).radius, 1.);
        preferences.proportional_radius = 0.37;
        assert_eq!(
            reach_for(&preferences, automatic(scaled)).radius,
            1.,
            "not chosen yet"
        );
        preferences.proportional_radius_set = true;
        preferences.proportional_falloff = Falloff::Round;
        preferences.proportional_connected = false;
        for world in [Mat4::IDENTITY, scaled] {
            assert_eq!(
                reach_for(&preferences, || automatic_radius(&plate, world)),
                Reach {
                    radius: 0.37,
                    falloff: Falloff::Round,
                    connected: false,
                }
            );
        }
    }

    #[test]
    fn the_automatic_radius_of_a_piece_stays_as_it_was_first_worked_out() {
        let plate = grid();
        let mut fixed = HashMap::new();
        let (piece, other) = (new_id(), new_id());
        assert_eq!(
            fixed_automatic(&mut fixed, &piece, &plate, Mat4::IDENTITY),
            0.25
        );
        // A move that grew the piece to four times its size leaves its radius as it was.
        let grown = Mat4::from_scale(Vec3::splat(4.));
        assert_eq!(fixed_automatic(&mut fixed, &piece, &plate, grown), 0.25);
        // Another piece gets its own, kept the same way.
        assert_eq!(fixed_automatic(&mut fixed, &other, &plate, grown), 1.);
        assert_eq!(
            fixed_automatic(&mut fixed, &other, &plate, Mat4::IDENTITY),
            1.
        );
    }

    #[test]
    fn the_status_says_the_radius_and_why_nothing_moves() {
        assert_eq!(metres(0.4), "0,40 m");
        assert_eq!(metres_up(0.62), "0,62 m");
        assert_eq!(metres_up(0.6201), "0,63 m");
        assert_eq!(metres_up(0.615), "0,62 m");
        assert_eq!(metres_up(100.), "100,00 m");
        assert_eq!(metres_up(150.), "mais de 100 m");
        assert_eq!(metres_up(0.001), "0,01 m");
        let source = grid();
        let id = centre_vertex(&source);
        let vertices = source.data().vertices.len();
        let weights = |radius, connected, ids: Vec<u32>| {
            let mut p = transform(
                source.clone(),
                Mode::Vertex,
                ids,
                Gizmo::Move,
                false,
                radius,
            );
            p.set_proportional(
                true,
                Reach {
                    radius,
                    falloff: Falloff::Smooth,
                    connected,
                },
            );
            p.proportional_weights().unwrap().clone()
        };
        let some = weights(0.3, true, vec![id]);
        assert_eq!(
            reach_text(&some, vertices, true, Count::InReach),
            format!("{} pontos no raio", some.affected())
        );
        assert_eq!(
            reach_text(&some, vertices, true, Count::Following),
            format!("{} pontos acompanham", some.affected())
        );
        // A radius smaller than the grid's step: the nearest vertex is 0,125 m away.
        let none = weights(0.05, false, vec![id]);
        let text = reach_text(&none, vertices, false, Count::InReach);
        assert!(
            text.starts_with("nenhum ponto no raio (o mais perto está a 0,1"),
            "{text}"
        );
        assert!(text.ends_with(" m)"), "{text}");
        let everything = weights(
            0.3,
            true,
            source.data().vertices.iter().map(|v| v.id).collect(),
        );
        assert_eq!(
            reach_text(&everything, vertices, true, Count::InReach),
            "todos os pontos já estão selecionados"
        );
        assert_eq!(
            segment(0.4, "23 pontos no raio"),
            "Proporcional · raio 0,40 m · 23 pontos no raio"
        );
        assert_eq!(counted(1, Count::Moved), "moveu também 1 ponto");
        assert_eq!(counted(1, Count::InReach), "1 ponto no raio");
    }

    #[test]
    fn a_lone_vertex_says_there_is_nothing_else_to_take() {
        // Two pieces joined in one mesh, a vertex alone on each side of the gap: with only the
        // connected part nothing is ever reachable, without it the far side is.
        let mut data = grid().data().clone();
        data.faces.clear();
        data.edges.clear();
        data.vertices.truncate(2);
        let mesh = EditableMesh::new(data).unwrap();
        let first = mesh.data().vertices[0].id;
        let mut p = transform(
            mesh.clone(),
            Mode::Vertex,
            vec![first],
            Gizmo::Move,
            false,
            0.01,
        );
        for (connected, said) in [
            (true, "nenhum outro ponto na parte ligada"),
            (false, "nenhum ponto no raio (o mais perto está a "),
        ] {
            p.set_proportional(
                true,
                Reach {
                    radius: 0.01,
                    falloff: Falloff::Smooth,
                    connected,
                },
            );
            let text = reach_text(
                p.proportional_weights().unwrap(),
                2,
                connected,
                Count::InReach,
            );
            assert!(text.starts_with(said), "{text}");
        }
        let mut single = mesh.data().clone();
        single.vertices.truncate(1);
        let lone = EditableMesh::new(single).unwrap();
        let mut q = transform(lone, Mode::Vertex, vec![first], Gizmo::Move, false, 0.01);
        q.set_proportional(
            true,
            Reach {
                radius: 0.01,
                falloff: Falloff::Smooth,
                connected: false,
            },
        );
        assert_eq!(
            reach_text(q.proportional_weights().unwrap(), 1, false, Count::InReach),
            "todos os pontos já estão selecionados"
        );
    }

    #[test]
    fn the_preview_hint_tells_the_radius_the_count_and_an_error() {
        let source = grid();
        let id = centre_vertex(&source);
        let mut p = transform(source, Mode::Vertex, vec![id], Gizmo::Move, true, 0.3);
        let count = p.proportional_weights().unwrap().affected();
        assert_eq!(
            p.proportional_hint().unwrap(),
            format!(
                "raio 0,30 m · {count} pontos acompanham · arraste a alça ou digite um valor · \
                 Enter aplica · Esc cancela"
            )
        );
        p.error = Some("O contorno cruza ou toca a si mesmo.".into());
        assert_eq!(
            p.proportional_hint().unwrap(),
            "O contorno cruza ou toca a si mesmo"
        );
        p.proportional.last_valid = Some(Setting {
            values: [0.1, 0., 0.],
            ..p.setting()
        });
        assert_eq!(
            p.proportional_hint().unwrap(),
            "O contorno cruza ou toca a si mesmo · soltar mantém a última posição válida"
        );
        p.set_proportional(false, p.proportional.reach);
        assert!(p.proportional_hint().is_none());
    }

    #[test]
    fn the_label_of_the_radius_keeps_off_the_axes() {
        let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(600., 400.));
        let ball = Rect::from_min_size(egui::pos2(510., 10.), Vec2::splat(80.));
        let size = Vec2::new(80., 18.);
        let place =
            |x: f32, y: f32, out: f32| label_place(view, Some(ball), egui::pos2(x, y), out, size);
        // Clear of them it is at the upper right, as without them.
        let free = place(200., 200., 50.);
        assert_eq!(free.min, egui::pos2(254., 132.));
        assert_eq!(
            free,
            label_place(view, None, egui::pos2(200., 200.), 50., size)
        );
        for (x, y, out) in [
            (450., 120., 70.),
            (550., 50., 30.),
            (300., 200., 190.),
            (590., 10., 500.),
            (560., 60., 4.),
        ] {
            let chip = place(x, y, out);
            assert!(view.contains_rect(chip), "{x} {y} {out}: {chip:?}");
            assert!(!ball.intersects(chip), "{x} {y} {out}: {chip:?}");
        }
    }
}
