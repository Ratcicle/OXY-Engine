//! The Arredondar card: the plan of the selection, the step of its width, its widest width, the
//! refusal the card stays open on and what the status line says about them.
use super::*;
use oxy_core::geometry::{bevel, operations};

/// The step of Largura on a piece whose box is under 1 on its longest side (a handle 0,1 thick),
/// where 0,01 would jump past the room in one or two steps.
pub(super) const FINE_STEP: f32 = 0.001;
/// The step of Largura on the other pieces, as before.
pub(super) const STEP: f32 = 0.01;

impl Preview {
    /// A bevel refused at its values. Its card stays open on the refusal, with the piece as it
    /// was: another width may do, and Esc or Cancelar cancel. A texture that needs to grow is
    /// not one, since the card asks for the copy.
    pub(super) fn holds_refusal(&self) -> bool {
        self.operation == Operation::Bevel && self.error.is_some() && !self.needs_space
    }
    /// What the end of a gesture does with a refused bevel: nothing is applied or cancelled, and
    /// the gesture is over, so losing the window's focus no longer cancels it. True when it held.
    pub(super) fn keep_refusal(&mut self) -> bool {
        if !self.holds_refusal() {
            return false;
        }
        self.numeric_edit = false;
        self.drag = None;
        true
    }
    /// A card that only its buttons, Enter and Esc end, never a click in the scene: one that
    /// waits for Aplicar, a refused Arredondar, and an Arredondar left on a width that passes
    /// by "Usar", with no gesture going on.
    pub(super) fn holds_card(&self) -> bool {
        self.waits_for_apply()
            || self.holds_refusal()
            || self.operation == Operation::Bevel
                && self.started
                && self.drag.is_none()
                && !self.numeric_edit
    }
    /// The values a drag of the handle starts from: a refused width past the widest starts at
    /// the widest, so that pulling the handle back moves it at once.
    pub(super) fn handle_base(&self) -> [f32; 3] {
        let mut base = self.values;
        if self.operation == Operation::Bevel
            && let Some(max) = self.bevel_max()
        {
            base[0] = base[0].min(max);
        }
        base
    }
    /// The step of the Largura field and of the handle: finer on a piece whose box, on its
    /// longest side in its own space, is under 1.
    pub(super) fn width_step(&self) -> f32 {
        let side = self
            .source
            .prepared()
            .bounds
            .map_or(0., |(min, max)| (max - min).max_element());
        if side < 1. { FINE_STEP } else { STEP }
    }
    /// Plans the bevel of the selection with the segments: what the card knows of its widest
    /// width. Asked for on arming and when the segments or the selection change, never on every
    /// frame, within the preview's time.
    pub(super) fn refresh_plan(&mut self) {
        self.plan = None;
        if self.operation != Operation::Bevel {
            return;
        }
        // The widest width is the same whatever width is asked; the plan only refuses none.
        let width = if self.values[0] > 0. {
            self.values[0]
        } else {
            self.width_step()
        };
        let mut plan = bevel::plan(
            &self.source,
            &self.selection,
            width,
            self.count,
            Some(bevel::PREVIEW_LIMIT),
        )
        .ok();
        // The clip's widest width is an estimate: other corners, a valence or the time may still
        // refuse it. The card offers it only once the width it would show has passed.
        if let Some(plan) = plan.as_mut()
            && plan.route == bevel::Route::Cuts
            && let Some(max) = plan.max_width
        {
            let passes = floor_to(max, self.width_step()).is_some_and(|shown| {
                bevel::apply_within(
                    &self.source,
                    &self.selection,
                    shown,
                    self.count,
                    Some(bevel::PREVIEW_LIMIT),
                )
                .is_ok()
            });
            if !passes {
                plan.max_width = None;
            }
        }
        self.plan = plan;
    }
    /// The widest width of the selection, rounded down to the field's step. None when no width
    /// rounds, or when the search ran out of time and says nothing about it.
    pub(super) fn bevel_max(&self) -> Option<f32> {
        let plan = self.plan.as_ref().filter(|plan| !plan.stopped)?;
        floor_to(plan.max_width?, self.width_step())
    }
    /// The width is the widest of the selection.
    pub(super) fn at_bevel_max(&self) -> bool {
        self.bevel_max()
            .is_some_and(|max| same_width(self.values[0], max, self.width_step()))
    }
    /// The width "Usar" offers under a refusal of the bevel itself: the widest of the selection
    /// when known, or the one the refusal checked to pass, rounded down to the step. None
    /// without a width that passes, when the bevel passed and a later step failed (the texture,
    /// which no width fixes), and when it would offer the width refused.
    pub(super) fn bevel_use(&self) -> Option<f32> {
        if !self.holds_refusal() {
            return None;
        }
        let refusal = self.refusal.as_ref()?;
        let step = self.width_step();
        self.bevel_max()
            .or_else(|| floor_to(refusal.fits?, step))
            .filter(|&width| !same_width(width, self.values[0], step))
    }
    /// What the status line says of a refused bevel or of the handle held at its widest.
    pub(super) fn bevel_status(&self) -> Option<&'static str> {
        if self.operation != Operation::Bevel {
            None
        } else if self.holds_refusal() {
            Some(if self.bevel_use().is_some() {
                "largura recusada · Usar ajusta · Esc cancela"
            } else if self.refusal.is_some() {
                "largura recusada · ajuste a largura ou Esc cancela"
            } else {
                // The bevel passed and the texture or the piece refused it.
                "prévia recusada · ajuste os valores ou Esc cancela"
            })
        } else if self.drag.is_some() && self.at_bevel_max() {
            Some("a alça parou no máximo desta seleção · solte para aplicar · Esc cancela")
        } else {
            None
        }
    }
    /// The bevel of the preview's source at its values, keeping where a refusal stopped it and
    /// the ends that step: the same analysis, with no search of the widest width.
    pub(super) fn bevel(&mut self) -> Result<operations::Output, String> {
        self.refusal = None;
        self.steps.clear();
        bevel::apply_with_steps(
            &self.source,
            &self.selection,
            self.values[0],
            self.count,
            Some(bevel::PREVIEW_LIMIT),
        )
        .map(|(output, steps)| {
            self.steps = steps;
            output
        })
        .map_err(|refusal| {
            let message = refusal.message.clone();
            self.refusal = Some(refusal);
            message
        })
    }
    /// The note of the ends that close in a step, for a preview that passed: without ids, in the
    /// place of the candidate's notes, with "Selecionar a curva toda" under it.
    pub(super) fn step_note(&self) -> Option<String> {
        (self.operation == Operation::Bevel
            && self.error.is_none()
            && !self.neutral()
            && !self.steps.is_empty())
        .then(|| step_text(&self.steps))
    }
    /// Adds to the selection of the source the edges that go on along the curves it rounds, at
    /// the turn the card uses, ready to be planned and previewed again from scratch. How many
    /// edges it added.
    pub(super) fn select_whole_curve(&mut self) -> usize {
        let grown =
            oxy_core::geometry::selection::along_curve(&self.source, &self.selection, CURVE_TURN);
        let added = grown.ids.len().saturating_sub(self.selection.ids.len());
        if added == 0 {
            return 0;
        }
        self.selection = grown;
        let vertices = self.selection.vertices(&self.source);
        self.center = vertices
            .iter()
            .filter_map(|&id| self.source.position(id))
            .sum::<Vec3>()
            / vertices.len().max(1) as f32;
        self.refresh_plan();
        self.previous = [f32::NAN; 3];
        // A choice on the card, not a gesture that the window's focus may end.
        self.numeric_edit = false;
        self.drag = None;
        added
    }
    /// What a refusal of the bevel itself marks in red on the source, in its own space: the
    /// selected edge or vertex that blocks, the selected ones it would reach and the vertex of
    /// the piece it would reach. None without a component of the source to mark.
    pub(super) fn refusal_marks(&self) -> Option<Marks> {
        if self.operation != Operation::Bevel || self.error.is_none() {
            return None;
        }
        let refusal = self.refusal.as_ref()?;
        let mut marks = Marks::default();
        if !self.mark(refusal.component?, &mut marks) {
            return None;
        }
        for &id in &refusal.reached_from {
            if self.mark(id, &mut marks) {
                marks.others += 1;
            }
        }
        if let Some(at) = refusal.reached.and_then(|v| self.source.position(v)) {
            marks.points.push(at);
            marks.reached = true;
        }
        Some(marks)
    }
    /// Adds the selected edge or vertex `id` of the source to `marks`; false when the source
    /// has none.
    fn mark(&self, id: u32, marks: &mut Marks) -> bool {
        if self.selection.mode == Mode::Vertex {
            if let Some(at) = self.source.position(id) {
                marks.points.push(at);
                return true;
            }
        } else if let Some(edge) = self.source.edge(id)
            && let [Some(a), Some(b)] = edge.vertices.map(|v| self.source.position(v))
        {
            marks.edges.push([a, b]);
            return true;
        }
        false
    }
    /// The line of the card under the refusal that says what is in red.
    pub(super) fn refusal_hint(&self) -> Option<&'static str> {
        let marks = self.refusal_marks()?;
        let vertex = self.selection.mode == Mode::Vertex;
        Some(match (vertex, marks.others > 0, marks.reached) {
            (false, true, _) => {
                "Em vermelho, a aresta que bloqueia e as arestas que ela alcançaria."
            }
            (false, false, true) => {
                "Em vermelho, a aresta que bloqueia e o vértice que ela alcançaria."
            }
            (false, false, false) => "Em vermelho, a aresta onde o arredondamento não fecha.",
            (true, true, _) => {
                "Em vermelho, o vértice que bloqueia e os vértices que ele alcançaria."
            }
            (true, false, true) => {
                "Em vermelho, o vértice que bloqueia e o vértice que ele alcançaria."
            }
            (true, false, false) => "Em vermelho, o vértice onde o arredondamento não fecha.",
        })
    }
}

/// The most the outline may turn from one edge to the next for "Selecionar a curva toda" to go
/// on: past the 46.8° of the inner arc of a smooth handle, short of the 86° of its tips.
pub(super) const CURVE_TURN: f32 = 60.;

/// What the viewport draws in red over the source of a refused bevel, in the piece's space.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Marks {
    /// The edge that blocks first, then the selected edges it would reach.
    pub(super) edges: Vec<[Vec3; 2]>,
    /// In Vertex mode the vertex that blocks and those it would reach; then the vertex of the
    /// piece the rounding would reach.
    pub(super) points: Vec<Vec3>,
    /// How many selected edges or vertices it would reach.
    pub(super) others: usize,
    /// It would reach a vertex of the piece.
    pub(super) reached: bool,
}

/// The note of `steps` as the card writes it: the count, and the cause when they share one.
pub(super) fn step_text(steps: &[bevel::Step]) -> String {
    let n = steps.len();
    let cause = |why: &bevel::StepWhy| std::mem::discriminant(why);
    let shared = steps
        .iter()
        .all(|step| cause(&step.why) == cause(&steps[0].why));
    if n == 1 {
        let why = match steps[0].why {
            bevel::StepWhy::NearlyStraight => "a borda continua quase reta depois dela",
            bevel::StepWhy::TurnsIn => "a borda volta para dentro depois dela",
            bevel::StepWhy::SlideTooLong(_) => {
                "a aresta vizinha é curta demais para o arredondamento deslizar por ela"
            }
        };
        format!("1 ponta termina em degrau: {why}.")
    } else if shared {
        let why = match steps[0].why {
            bevel::StepWhy::NearlyStraight => "a borda continua quase reta depois delas",
            bevel::StepWhy::TurnsIn => "a borda volta para dentro depois delas",
            bevel::StepWhy::SlideTooLong(_) => {
                "as arestas vizinhas são curtas demais para o arredondamento deslizar por elas"
            }
        };
        format!("{n} pontas terminam em degrau: {why}.")
    } else {
        format!("{n} pontas terminam em degrau, onde a borda não segue a curva.")
    }
}
/// The notice of "Selecionar a curva toda": how many edges it added and how many are selected.
pub(super) fn whole_curve_text(added: usize, total: usize) -> String {
    match added {
        0 => "A curva já está toda selecionada.".into(),
        1 => format!("Curva toda selecionada: 1 aresta a mais, {total} no total."),
        _ => format!("Curva toda selecionada: {added} arestas a mais, {total} no total."),
    }
}

/// What native QA reads of an Arredondar card in preview.
#[cfg(test)]
pub(crate) struct QaBevel {
    pub(crate) width: f32,
    pub(crate) widest: Option<f32>,
    /// The width "Usar" offers.
    pub(crate) offered: Option<f32>,
    pub(crate) error: Option<String>,
    pub(crate) holds_refusal: bool,
    /// A click in the scene leaves the card as it is.
    pub(crate) holds_card: bool,
    /// The field or the handle is in a gesture, which losing the window's focus cancels.
    pub(crate) gesture: bool,
    pub(crate) needs_space: bool,
    /// The piece shows the mesh before the operation, with its selection.
    pub(crate) shows_source: bool,
    /// The Console has a message with the refusal, as a notice or "Operação cancelada".
    pub(crate) refusal_logged: bool,
    /// In preview, not the card of the last operation.
    pub(crate) armed: bool,
    /// The selected edges or vertices of the source.
    pub(crate) selected: usize,
    /// The vertices and faces of the source.
    pub(crate) source: (usize, usize),
    /// The note of the ends in a step.
    pub(crate) step_note: Option<String>,
    /// The line that says what the red marks.
    pub(crate) red_hint: Option<&'static str>,
}
#[cfg(test)]
impl Editor {
    /// The smooth C handle of the tests, built as create_curve builds it, and the edges of the
    /// inner arc of its front cap from the bottom tip up.
    pub(crate) fn qa_smooth_handle() -> (EditableMesh, Vec<u32>) {
        let mesh = tests::smooth_handle();
        let arc = tests::inner_arc(&mesh);
        (mesh, arc)
    }
    /// The Arredondar in preview or, without one, the card of the last operation.
    pub(crate) fn qa_bevel(&self) -> Option<QaBevel> {
        let armed = self.modeling.preview.is_some();
        let p = self
            .modeling
            .preview
            .as_ref()
            .or_else(|| self.modeling.last_operation.as_ref().map(|l| &l.source))?;
        if p.operation != Operation::Bevel {
            return None;
        }
        let shows_source = self
            .scene()
            .entity(&p.entity)
            .is_some_and(|e| e.mesh.as_ref() == Some(&p.source))
            && self.modeling.selection == p.selection;
        Some(QaBevel {
            width: p.values[0],
            widest: p.bevel_max(),
            offered: p.bevel_use(),
            error: p.error.clone(),
            holds_refusal: p.holds_refusal(),
            holds_card: p.holds_card(),
            gesture: p.drag.is_some() || p.numeric_edit,
            needs_space: p.needs_space,
            shows_source,
            refusal_logged: p
                .error
                .as_ref()
                .is_some_and(|error| self.console.messages.iter().any(|m| m.contains(error))),
            armed,
            selected: p.selection.ids.len(),
            source: (p.source.data().vertices.len(), p.source.data().faces.len()),
            step_note: p.step_note(),
            red_hint: p.refusal_hint(),
        })
    }
}

/// `width` rounded down to a multiple of `step`, taking a width that is already one as itself
/// whatever its float says. None when that leaves nothing.
pub(super) fn floor_to(width: f32, step: f32) -> Option<f32> {
    let per_unit = per_unit(step);
    let steps = f64::from(width) * per_unit;
    let nearest = steps.round();
    // Within the float's error of a multiple, the width is that multiple.
    let steps = if (steps - nearest).abs() <= 2e-7 * steps.abs() + 1e-6 {
        nearest
    } else {
        steps.floor()
    };
    let floored = (steps / per_unit) as f32;
    (floored > 0.).then_some(floored)
}
/// The drag speed of the Largura field for `step`, as the decimal it is: the float of 0,01
/// widened to f64 is a hair under it, and the field would show three decimals for it.
pub(super) fn field_speed(step: f32) -> f64 {
    1. / per_unit(step)
}
/// How many steps make a unit: 1000 for 0,001. Dividing by it gives the float nearest to the
/// decimal width, which multiplying by the float of the step misses ("0.047000002").
fn per_unit(step: f32) -> f64 {
    (1. / f64::from(step)).round().max(1.)
}
/// Two widths the field shows the same.
pub(super) fn same_width(a: f32, b: f32, step: f32) -> bool {
    (a - b).abs() <= step * 1e-3
}
/// A width as the card writes it: the decimal comma and the step's decimals.
pub(super) fn written(width: f32, step: f32) -> String {
    let decimals = if step < STEP { 3 } else { 2 };
    format!("{width:.decimals$}").replace('.', ",")
}
/// The width the handle gives: its width at the press moved by `distance`, never below zero,
/// snapped to `snap` (the field's step, unless Alt is held) and held at `max` when the widest
/// width is known, after the snap so that it never hides the widest.
pub(super) fn handle_width(base: f32, distance: f32, snap: Option<f32>, max: Option<f32>) -> f32 {
    let mut width = (base + distance).max(0.);
    if let Some(step) = snap {
        let per_unit = per_unit(step);
        width = ((f64::from(width) * per_unit).round() / per_unit) as f32;
    }
    max.map_or(width, |max| width.min(max))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use oxy_core::geometry::curve;

    /// The cube of 1 with one edge selected, armed and started.
    fn cube_edge() -> Preview {
        let source = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
        let edge = source.data().edges[0].id;
        let selection = Components {
            mode: Mode::Edge,
            ids: vec![edge],
            through: false,
        };
        let mut p = Preview::sample(source, selection, Operation::Bevel);
        p.started = true;
        p.count = 2;
        p.refresh_plan();
        p
    }
    /// A square plate 0,4 wide and 0,1 thick with the outline of its front cap selected: a
    /// piece under 1, whose loop the strips round.
    pub(in crate::app::modeling) fn small_plate() -> Preview {
        let outline = curve::Curve {
            points: [(0., 0.), (0.4, 0.), (0.4, 0.4), (0., 0.4)]
                .map(|(x, y)| curve::Point {
                    at: glam::Vec2::new(x, y),
                    corner: true,
                })
                .to_vec(),
            closed: true,
            segments: 1,
            mirror: None,
        };
        let shape = curve::Shape::Plate(curve::Plate {
            thickness: 0.1,
            side: curve::Side::Center,
            smooth_walls: true,
            fill: curve::Fill::Single,
        });
        let source = curve::build(&outline, &shape, Mat4::IDENTITY).unwrap().mesh;
        let front = source
            .data()
            .vertices
            .iter()
            .map(|v| v.position[2])
            .fold(f32::MIN, f32::max);
        let ids = source
            .data()
            .edges
            .iter()
            .filter(|e| {
                e.vertices
                    .iter()
                    .all(|&v| (source.position(v).unwrap().z - front).abs() < 1e-5)
            })
            .map(|e| e.id)
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 4);
        let selection = Components {
            mode: Mode::Edge,
            ids,
            through: false,
        };
        let mut p = Preview::sample(source, selection, Operation::Bevel);
        p.started = true;
        p.refresh_plan();
        p
    }

    #[test]
    fn the_width_steps_by_a_thousandth_on_a_piece_under_1() {
        let cube = cube_edge();
        assert_eq!(cube.width_step(), STEP);
        let plate = small_plate();
        assert_eq!(plate.width_step(), FINE_STEP);
        assert_eq!(written(0.02, plate.width_step()), "0,020");
        assert_eq!(written(0.05, cube.width_step()), "0,05");
    }

    #[test]
    fn the_plan_gives_the_widest_width_rounded_down_to_the_step() {
        let plate = small_plate();
        let plan = plate.plan.as_ref().expect("the plate plans");
        let widest = plan.max_width.expect("a width rounds the plate");
        let max = plate.bevel_max().unwrap();
        assert!(max <= widest && widest - max < FINE_STEP, "{max} {widest}");
        assert_eq!(floor_to(max, FINE_STEP), Some(max));
        // The widest rounds, and a step past it does not.
        let mut p = plate.clone();
        p.values[0] = max;
        p.bevel().unwrap();
        p.values[0] = widest + 2. * FINE_STEP;
        assert!(p.bevel().is_err());
        // A plan stopped by its time says nothing of the widest width.
        let mut stopped = plate.clone();
        if let Some(plan) = stopped.plan.as_mut() {
            plan.stopped = true;
            plan.max_width = None;
        }
        assert_eq!(stopped.bevel_max(), None);
        // Only the segments and the selection ask for the plan again: the width keeps it.
        let mut again = plate.clone();
        again.values[0] = 0.02;
        again.refresh_plan();
        assert_eq!(again.bevel_max(), plate.bevel_max());
    }

    #[test]
    fn rounding_down_keeps_a_width_that_is_already_a_step() {
        assert_eq!(floor_to(0.047, 0.001), Some(0.047));
        assert_eq!(floor_to(0.0479, 0.001), Some(0.047));
        assert_eq!(floor_to(0.4499, 0.01), Some(0.44));
        assert_eq!(floor_to(0.0999, 0.01), Some(0.09));
        assert_eq!(floor_to(99.99, 0.01), Some(99.99));
        assert_eq!(floor_to(0.0004, 0.001), None);
        assert_eq!(written(0.047, 0.001), "0,047");
        assert_eq!(written(0.44, 0.01), "0,44");
        assert_eq!(field_speed(STEP), 0.01);
        assert_eq!(field_speed(FINE_STEP), 0.001);
    }

    #[test]
    fn the_handle_snaps_to_the_field_step_and_stops_at_the_widest() {
        // Snapped to the step of the field, not to the grid of 0,25.
        assert_eq!(handle_width(0., 0.0234, Some(0.001), None), 0.023);
        assert_eq!(handle_width(0., 0.0236, Some(0.01), None), 0.02);
        assert_eq!(handle_width(0.02, 0.0034, Some(0.001), None), 0.023);
        // Alt lets it go between the steps.
        assert_eq!(handle_width(0., 0.0234, None, None), 0.0234);
        // Never below zero.
        assert_eq!(handle_width(0.01, -0.5, Some(0.001), None), 0.);
        // Held at the widest, with or without the snap.
        assert_eq!(handle_width(0., 5., Some(0.001), Some(0.047)), 0.047);
        assert_eq!(handle_width(0., 5., None, Some(0.047)), 0.047);
        assert_eq!(handle_width(0., 0.03, Some(0.001), Some(0.047)), 0.03);
        // At the widest the status line says the handle stopped there.
        let mut p = small_plate();
        let max = p.bevel_max().unwrap();
        p.values[0] = handle_width(0., 10., Some(p.width_step()), p.bevel_max());
        assert!(p.at_bevel_max());
        assert_eq!(p.bevel_status(), None, "no drag, no word of the handle");
        p.drag = Some(Drag {
            axis: None,
            start: Pos2::ZERO,
            direction: Vec2::X,
            base: [0.; 3],
            plane_origin: Vec3::ZERO,
            plane_normal: Vec3::Z,
            world_axis: Vec3::X,
            start_world: Vec3::ZERO,
        });
        assert_eq!(
            p.bevel_status(),
            Some("a alça parou no máximo desta seleção · solte para aplicar · Esc cancela")
        );
        p.values[0] = max - p.width_step();
        assert!(!p.at_bevel_max());
        assert_eq!(p.bevel_status(), None);
    }

    #[test]
    fn a_refused_bevel_holds_its_card_and_offers_a_width_that_passes() {
        let mut p = cube_edge();
        p.values[0] = 1.5;
        p.numeric_edit = true;
        p.error = p.bevel().err();
        assert!(p.error.is_some());
        assert!(p.holds_refusal());
        // Aplicar is off, and Enter waits for a width that passes.
        assert_eq!(p.blocked(), p.error);
        // The end of the gesture keeps it as it is and ends the gesture.
        assert!(p.keep_refusal());
        assert!(!p.numeric_edit && p.drag.is_none());
        assert!(p.error.is_some() && p.values[0] == 1.5);
        // "Usar" offers the widest width, written with the step.
        let offered = p.bevel_use().unwrap();
        assert_eq!(Some(offered), p.bevel_max());
        assert_eq!(
            p.bevel_status(),
            Some("largura recusada · Usar ajusta · Esc cancela")
        );
        // Without a plan the width the refusal checked is offered, rounded down.
        p.plan = None;
        let fits = p.refusal.as_ref().and_then(|r| r.fits);
        assert_eq!(p.bevel_use(), fits.and_then(|f| floor_to(f, STEP)));
        // Without any width that passes there is no button.
        if let Some(refusal) = p.refusal.as_mut() {
            refusal.fits = None;
        }
        assert_eq!(p.bevel_use(), None);
        assert_eq!(
            p.bevel_status(),
            Some("largura recusada · ajuste a largura ou Esc cancela")
        );
        // The texture that must grow keeps its own way: the card asks for the copy.
        p.needs_space = true;
        assert!(!p.holds_refusal() && !p.keep_refusal());
        assert_eq!(p.blocked(), None);
        // A width that passes leaves nothing to hold.
        let mut p = cube_edge();
        p.values[0] = p.bevel_max().unwrap();
        p.error = p.bevel().err();
        assert_eq!(p.error, None);
        assert!(!p.holds_refusal() && p.blocked().is_none());
    }

    #[test]
    fn the_handle_of_a_refused_width_starts_at_the_widest_and_pulls_back_at_once() {
        let mut p = small_plate();
        let max = p.bevel_max().unwrap();
        let step = p.width_step();
        p.values[0] = 0.15;
        p.error = p.bevel().err();
        assert!(p.keep_refusal());
        let base = p.handle_base();
        assert_eq!(base[0], max);
        // On the press the width is the widest, and the first pull inward reduces it.
        assert_eq!(handle_width(base[0], 0., Some(step), p.bevel_max()), max);
        let back = handle_width(base[0], -0.01, Some(step), p.bevel_max());
        assert!(same_width(back, max - 0.01, step), "{back} {max}");
        // A width under the widest starts where it is.
        p.values[0] = 0.02;
        assert_eq!(p.handle_base()[0], 0.02);
        // Without a widest width nothing holds it.
        p.values[0] = 0.15;
        p.plan = None;
        assert_eq!(p.handle_base()[0], 0.15);
    }

    #[test]
    fn a_click_in_the_scene_never_ends_a_held_bevel_card() {
        let mut p = cube_edge();
        // "Usar" left a width that passes, with no gesture going on.
        p.values[0] = p.bevel_max().unwrap();
        p.error = p.bevel().err();
        assert_eq!(p.error, None);
        assert!(p.holds_card());
        // While the field or the handle is in a gesture, the gesture ends it as before.
        p.numeric_edit = true;
        assert!(!p.holds_card());
        p.numeric_edit = false;
        let mut armed = p.clone();
        armed.started = false;
        assert!(!armed.holds_card(), "nothing chosen yet");
        // A refused width holds it whatever the gesture.
        p.values[0] = 1.5;
        p.numeric_edit = true;
        p.error = p.bevel().err();
        assert!(p.holds_refusal() && p.holds_card());
        // Another operation that does not wait for Aplicar does not.
        let mut extrude = p.clone();
        extrude.operation = Operation::Extrude;
        extrude.numeric_edit = false;
        assert!(!extrude.holds_card());
    }

    #[test]
    fn usar_offers_no_width_where_the_width_is_not_what_refused() {
        // The bevel passed and the texture refused it: no width fixes that.
        let mut p = cube_edge();
        p.values[0] = 0.05;
        p.error = p.bevel().err();
        assert_eq!(p.error, None);
        p.error = Some("Textura não carregada; cancele e abra a pintura para recarregar.".into());
        assert!(p.holds_refusal() && p.refusal.is_none());
        assert!(p.bevel_max().is_some());
        assert_eq!(p.bevel_use(), None);
        assert_eq!(
            p.bevel_status(),
            Some("prévia recusada · ajuste os valores ou Esc cancela")
        );
        // Nor does it offer the width it refused.
        let mut p = cube_edge();
        let max = p.bevel_max().unwrap();
        p.values[0] = 1.5;
        p.error = p.bevel().err();
        assert!(p.refusal.is_some());
        p.values[0] = max;
        assert_eq!(p.bevel_use(), None);
        assert_eq!(
            p.bevel_status(),
            Some("largura recusada · ajuste a largura ou Esc cancela")
        );
    }

    #[test]
    fn the_clip_estimate_is_no_widest_width_when_it_is_refused() {
        // The apex of a pyramid meets more edges than the clip rounds: its rule of 45 % gives a
        // width, but no width passes.
        let source = primitives::generate(Primitive::Pyramid, 8, Default::default()).unwrap();
        let apex = source
            .data()
            .vertices
            .iter()
            .max_by(|a, b| a.position[1].total_cmp(&b.position[1]))
            .unwrap()
            .id;
        let selection = Components {
            mode: Mode::Vertex,
            ids: vec![apex],
            through: false,
        };
        let mut p = Preview::sample(source, selection, Operation::Bevel);
        p.started = true;
        p.count = 2;
        p.refresh_plan();
        let plan = p.plan.as_ref().expect("the apex plans");
        assert_eq!(plan.route, bevel::Route::Cuts);
        assert_eq!(plan.max_width, None);
        assert_eq!(p.bevel_max(), None);
        p.values[0] = 0.2;
        p.error = p.bevel().err();
        assert!(p.holds_refusal());
        assert_eq!(p.bevel_use(), None);
        // A cube's corner, which the clip takes, keeps its widest width.
        let source = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
        let corner = source.data().vertices[0].id;
        let selection = Components {
            mode: Mode::Vertex,
            ids: vec![corner],
            through: false,
        };
        let mut p = Preview::sample(source, selection, Operation::Bevel);
        p.started = true;
        p.count = 2;
        p.refresh_plan();
        let max = p.bevel_max().expect("a cube corner rounds");
        p.values[0] = max;
        assert!(p.bevel().is_ok());
    }

    /// The smooth C handle the person drew (07-asa.json), built as create_curve builds it: three
    /// segments a span, the tips as corners, 0,1 thick on the middle of the plane.
    pub(crate) fn smooth_handle() -> EditableMesh {
        let outline = curve::Curve {
            points: SMOOTH_C
                .map(|(x, y, corner)| curve::Point {
                    at: glam::Vec2::new(x, y),
                    corner,
                })
                .to_vec(),
            closed: true,
            segments: 3,
            mirror: None,
        };
        let shape = curve::Shape::Plate(curve::Plate {
            thickness: 0.1,
            side: curve::Side::Center,
            smooth_walls: true,
            fill: curve::Fill::Single,
        });
        curve::build(&outline, &shape, Mat4::IDENTITY).unwrap().mesh
    }
    /// The points of the smooth handle: the outer arc, then the inner one.
    const SMOOTH_C: [(f32, f32, bool); 12] = [
        (0.37, 0.82, true),
        (0.55, 0.80, false),
        (0.65, 0.62, false),
        (0.65, 0.40, false),
        (0.55, 0.22, false),
        (0.37, 0.20, true),
        (0.37, 0.32, true),
        (0.50, 0.34, false),
        (0.54, 0.45, false),
        (0.54, 0.57, false),
        (0.50, 0.68, false),
        (0.37, 0.70, true),
    ];
    /// The edges of the inner arc of the handle's front cap, from its bottom tip up.
    pub(crate) fn inner_arc(mesh: &EditableMesh) -> Vec<u32> {
        let round = |p: Vec3| glam::Vec2::new(p.x - 0.37, p.y - 0.51).length();
        let mut arc: Vec<(f32, u32)> = mesh
            .data()
            .edges
            .iter()
            .filter_map(|e| {
                let [a, b] = e.vertices.map(|v| mesh.position(v).unwrap());
                let front = (a.z - 0.05).abs() < 1e-5 && (b.z - 0.05).abs() < 1e-5;
                (front && round(a) < 0.24 && round(b) < 0.24).then_some(((a.y + b.y) / 2., e.id))
            })
            .collect();
        arc.sort_by(|a, b| a.0.total_cmp(&b.0));
        arc.into_iter().map(|(_, id)| id).collect()
    }
    /// The handle with the five lowest edges of its inner arc selected, armed, started and
    /// previewed at 0,02 with three segments.
    pub(crate) fn inner_arm() -> Preview {
        let source = smooth_handle();
        let arc = inner_arc(&source);
        assert_eq!(arc.len(), 15, "three segments a span");
        let selection = Components {
            mode: Mode::Edge,
            ids: arc[..5].to_vec(),
            through: false,
        };
        let mut p = Preview::sample(source, selection, Operation::Bevel);
        p.started = true;
        p.count = 3;
        p.values[0] = 0.02;
        p.refresh_plan();
        p.error = p.bevel().err();
        p
    }

    #[test]
    fn the_inner_arm_of_the_handle_steps_and_the_whole_curve_rounds_without_one() {
        let mut p = inner_arm();
        assert_eq!(p.error, None);
        // Its upper end closes in a step where the arc turns in; the tip slides.
        assert_eq!(p.steps.len(), 1, "{:?}", p.steps);
        assert_eq!(p.steps[0].why, bevel::StepWhy::TurnsIn);
        assert_eq!(
            p.step_note().as_deref(),
            Some("1 ponta termina em degrau: a borda volta para dentro depois dela.")
        );
        // The same analysis as the plan's.
        let plan = bevel::plan(&p.source, &p.selection, 0.02, 3, None).unwrap();
        assert_eq!(plan.steps, p.steps);
        // "Selecionar a curva toda" takes the rest of the inner arc and stops at the tips.
        let before = p.center;
        let added = p.select_whole_curve();
        assert_eq!(added, 10);
        let mut whole = p.selection.ids.clone();
        whole.sort_unstable();
        let mut arc = inner_arc(&p.source);
        arc.sort_unstable();
        assert_eq!(whole, arc);
        assert_eq!(
            whole_curve_text(added, p.selection.ids.len()),
            "Curva toda selecionada: 10 arestas a mais, 15 no total."
        );
        assert!(p.previous[0].is_nan() && !p.numeric_edit);
        assert!(p.center != before, "the handle follows the selection");
        assert!(p.bevel_max().is_some(), "planned again");
        // Previewed again, the whole arc rounds with no step: a strip of three faces on each of
        // the 15 edges, and a point of the section more than the faces on each of the 16 vertices.
        let output = p.bevel().unwrap();
        assert!(p.steps.is_empty() && p.step_note().is_none());
        let source = p.source.data();
        let after = output.mesh.data();
        assert_eq!(
            (
                after.vertices.len() - source.vertices.len(),
                after.faces.len() - source.faces.len()
            ),
            (16 * 3, 15 * 3)
        );
        // Again, nothing is left to add.
        assert_eq!(p.select_whole_curve(), 0);
        assert_eq!(whole_curve_text(0, 15), "A curva já está toda selecionada.");
        assert_eq!(
            whole_curve_text(1, 2),
            "Curva toda selecionada: 1 aresta a mais, 2 no total."
        );
    }

    #[test]
    fn the_step_note_says_the_count_and_the_cause() {
        let step = |why| bevel::Step {
            edge: 1,
            vertex: 2,
            why,
        };
        use bevel::StepWhy::*;
        let cases = [
            (
                vec![step(NearlyStraight)],
                "1 ponta termina em degrau: a borda continua quase reta depois dela.",
            ),
            (
                vec![step(TurnsIn)],
                "1 ponta termina em degrau: a borda volta para dentro depois dela.",
            ),
            (
                vec![step(SlideTooLong(3))],
                "1 ponta termina em degrau: a aresta vizinha é curta demais para o arredondamento deslizar por ela.",
            ),
            (
                vec![step(NearlyStraight); 2],
                "2 pontas terminam em degrau: a borda continua quase reta depois delas.",
            ),
            (
                vec![step(TurnsIn); 3],
                "3 pontas terminam em degrau: a borda volta para dentro depois delas.",
            ),
            (
                vec![step(SlideTooLong(3)), step(SlideTooLong(4))],
                "2 pontas terminam em degrau: as arestas vizinhas são curtas demais para o arredondamento deslizar por elas.",
            ),
            (
                vec![step(TurnsIn), step(SlideTooLong(3)), step(NearlyStraight)],
                "3 pontas terminam em degrau, onde a borda não segue a curva.",
            ),
        ];
        for (steps, text) in cases {
            assert_eq!(step_text(&steps), text);
        }
        // No note at width 0, on a refusal or for another operation.
        let mut p = inner_arm();
        assert!(p.step_note().is_some());
        p.values[0] = 0.;
        assert!(p.step_note().is_none());
        p.values[0] = 0.02;
        p.error = Some("Recusada.".into());
        assert!(p.step_note().is_none());
    }

    #[test]
    fn a_refusal_marks_in_red_what_blocks_and_what_it_would_reach() {
        // Past the room of the plate's outline: the strips of the selected edges would overlap.
        let mut p = small_plate();
        p.values[0] = 0.3;
        p.error = p.bevel().err();
        let refusal = p.refusal.clone().expect("0,3 is past the room");
        let component = refusal.component.expect("an edge blocks");
        let marks = p.refusal_marks().expect("something to mark");
        let edge = p.source.edge(component).unwrap();
        let ends = edge.vertices.map(|v| p.source.position(v).unwrap());
        assert_eq!(marks.edges[0], ends);
        assert_eq!(marks.others, refusal.reached_from.len());
        assert_eq!(marks.reached, refusal.reached.is_some());
        assert_eq!(marks.edges.len(), 1 + marks.others);
        let hint = p.refusal_hint().unwrap();
        assert!(hint.starts_with("Em vermelho, a aresta"), "{hint}");
        // The three lines, by what it would reach.
        let mut q = p.clone();
        let r = q.refusal.as_mut().unwrap();
        r.reached_from = refusal_others(&p);
        r.reached = None;
        assert_eq!(
            q.refusal_hint(),
            Some("Em vermelho, a aresta que bloqueia e as arestas que ela alcançaria.")
        );
        let r = q.refusal.as_mut().unwrap();
        r.reached_from.clear();
        r.reached = Some(ends_vertex(&p));
        assert_eq!(
            q.refusal_hint(),
            Some("Em vermelho, a aresta que bloqueia e o vértice que ela alcançaria.")
        );
        let marks = q.refusal_marks().unwrap();
        assert_eq!((marks.edges.len(), marks.points.len()), (1, 1));
        q.refusal.as_mut().unwrap().reached = None;
        assert_eq!(
            q.refusal_hint(),
            Some("Em vermelho, a aresta onde o arredondamento não fecha.")
        );
        // Nothing in red without a component of the source, a refusal or an error.
        q.refusal.as_mut().unwrap().component = Some(u32::MAX);
        assert_eq!(q.refusal_marks(), None);
        assert_eq!(q.refusal_hint(), None);
        let mut passed = p.clone();
        passed.error = None;
        assert_eq!(passed.refusal_hint(), None);
    }

    #[test]
    fn a_refused_vertex_is_marked_as_a_vertex() {
        let source = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
        let corner = source.data().vertices[0].id;
        let selection = Components {
            mode: Mode::Vertex,
            ids: vec![corner],
            through: false,
        };
        let mut p = Preview::sample(source, selection, Operation::Bevel);
        p.started = true;
        p.count = 2;
        p.error = Some("Recusada.".into());
        p.refusal = Some(bevel::Refusal::from("Recusada."));
        assert_eq!(p.refusal_hint(), None, "no component");
        let other = p.source.data().vertices[1].id;
        let r = p.refusal.as_mut().unwrap();
        r.component = Some(corner);
        assert_eq!(
            p.refusal_hint(),
            Some("Em vermelho, o vértice onde o arredondamento não fecha.")
        );
        p.refusal.as_mut().unwrap().reached = Some(other);
        assert_eq!(
            p.refusal_hint(),
            Some("Em vermelho, o vértice que bloqueia e o vértice que ele alcançaria.")
        );
        p.refusal.as_mut().unwrap().reached_from = vec![other];
        assert_eq!(
            p.refusal_hint(),
            Some("Em vermelho, o vértice que bloqueia e os vértices que ele alcançaria.")
        );
        let marks = p.refusal_marks().unwrap();
        assert!(marks.edges.is_empty());
        assert_eq!(marks.points.len(), 3);
        assert_eq!(marks.points[0], p.source.position(corner).unwrap());
    }

    /// The selected edges of `p` but the one that blocks.
    fn refusal_others(p: &Preview) -> Vec<u32> {
        let component = p.refusal.as_ref().and_then(|r| r.component);
        p.selection
            .ids
            .iter()
            .copied()
            .filter(|&id| Some(id) != component)
            .take(2)
            .collect()
    }
    /// A vertex of the source that no selected edge has.
    fn ends_vertex(p: &Preview) -> u32 {
        let used = p.selection.vertices(&p.source);
        p.source
            .data()
            .vertices
            .iter()
            .map(|v| v.id)
            .find(|id| !used.contains(id))
            .unwrap()
    }
}
