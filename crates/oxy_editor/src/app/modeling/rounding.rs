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
        self.plan = bevel::plan(
            &self.source,
            &self.selection,
            width,
            self.count,
            Some(bevel::PREVIEW_LIMIT),
        )
        .ok();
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
    /// The width "Usar" offers under a refusal: the widest of the selection when known, or the
    /// one the refusal checked to pass, rounded down to the step. None without a width that
    /// passes.
    pub(super) fn bevel_use(&self) -> Option<f32> {
        if !self.holds_refusal() {
            return None;
        }
        let step = self.width_step();
        self.bevel_max()
            .or_else(|| floor_to(self.refusal.as_ref()?.fits?, step))
    }
    /// What the status line says of a refused bevel or of the handle held at its widest.
    pub(super) fn bevel_status(&self) -> Option<&'static str> {
        if self.operation != Operation::Bevel {
            None
        } else if self.holds_refusal() {
            Some(if self.bevel_use().is_some() {
                "largura recusada · Usar ajusta · Esc cancela"
            } else {
                "largura recusada · ajuste a largura ou Esc cancela"
            })
        } else if self.drag.is_some() && self.at_bevel_max() {
            Some("a alça parou no máximo desta seleção · solte para aplicar · Esc cancela")
        } else {
            None
        }
    }
    /// The bevel of the preview's source at its values, keeping where a refusal stopped it.
    pub(super) fn bevel(&mut self) -> Result<operations::Output, String> {
        self.refusal = None;
        bevel::apply_detailed(
            &self.source,
            &self.selection,
            self.values[0],
            self.count,
            Some(bevel::PREVIEW_LIMIT),
        )
        .map_err(|refusal| {
            let message = refusal.message.clone();
            self.refusal = Some(refusal);
            message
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
        p.refusal = None;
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
}
