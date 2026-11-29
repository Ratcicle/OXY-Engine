//! What the view draws of a curve being drawn: the sampled line and its samples, the clicked
//! points (round Suave, square Canto), the middle line or the axis with its tab, the half the
//! mirror or the lathe makes on the other side, red where the line crosses itself or passes the
//! axis, the rubber band to the next point and the "+" of an insertion. The result itself is a
//! piece of the view's scene: see-through in the drawing's view, solid out of it.
use super::gesture::{self, Shown, Target};
use super::tool::{CurveTool, Kind};
use super::*;
use crate::theme;
use egui::{Stroke, StrokeKind};
use oxy_core::geometry::curve::Line;
use oxy_render::collider_debug::project;

/// The opacity of the result's faces while it is drawn over the picture.
const SEE_THROUGH: f32 = 0.3;
/// Its edges then, over everything: a light line that reads on the picture.
const GHOST_EDGES: [f32; 4] = [0.95, 0.95, 0.97, 0.45];
const POINT_RADIUS: f32 = 5.;
const SAMPLE_RADIUS: f32 = 2.;

impl Editor {
    /// The drawing as the view shows it in `rect`; the tab only while the camera is in the
    /// drawing's view.
    pub(super) fn curve_shown(&self, rect: Rect) -> Shown {
        let Some(session) = self.modeling.curve.as_ref() else {
            return Shown::default();
        };
        let tool = &session.tool;
        let Some(frame) = tool.frame() else {
            return Shown::default();
        };
        let screen = |world: Vec3| project(&self.camera, rect, world);
        let points = tool
            .drawing
            .points
            .iter()
            .map(|p| screen(frame.world_point(p.at)))
            .collect();
        let (outline, outline_closed) = tool.outcome().map_or((Vec::new(), false), |o| {
            (
                o.outline
                    .iter()
                    .map(|c| tool.curve_world(*c).and_then(screen))
                    .collect(),
                o.outline_closed,
            )
        });
        let line = tool.line_shown().then(|| {
            let origin = tool.line_origin();
            let along = match tool.settings().line {
                Line::Vertical => glam::Vec2::Y,
                Line::Horizontal => glam::Vec2::X,
            };
            Some([
                screen(frame.world_point(origin))?,
                screen(frame.world_point(origin + along))?,
            ])
        });
        let line = line.flatten();
        let tab = line
            .filter(|_| self.curve_in_view())
            .and_then(|line| gesture::tab(line, rect, tool.settings().line));
        Shown {
            points,
            outline,
            outline_closed,
            line,
            tab,
        }
    }

    /// The overlay of the curve over the view.
    pub(super) fn draw_curve(&self, ui: &egui::Ui, rect: Rect, shown: &Shown) {
        let Some(session) = self.modeling.curve.as_ref() else {
            return;
        };
        let tool = &session.tool;
        let Some(frame) = tool.frame() else {
            return;
        };
        let painter = ui.painter_at(rect);
        let in_view = self.curve_in_view();
        let screen = |at: glam::Vec2| project(&self.camera, rect, frame.world_point(at));
        let line_stroke = Stroke::new(1.2, theme::CURVE_LINE);
        // The middle line or the axis: across the view in it, along the drawing out of it.
        if let Some(line) = shown.line {
            let ends = if in_view {
                gesture::across_rect(line, rect)
            } else {
                line_extent(tool).and_then(|[a, b]| Some([screen(a)?, screen(b)?]))
            };
            if let Some(ends) = ends {
                painter.add(egui::Shape::dashed_line(&ends, line_stroke, 7., 5.));
            }
        }
        if let Some(tab) = shown.tab {
            let held = matches!(session.pointer.press, Some(gesture::Press::Line(_)))
                || session.pointer.hover == Some(Target::Tab);
            draw_tab(&painter, tab, tool, held);
        }
        let outcome = tool.outcome();
        // The other side: the mirrored half of a Placa, the turned side of a Torno. It is faint
        // only while the half is open; once it is closed on the line, the whole outline is the
        // curve and reads as one.
        let half_open = outcome.is_some_and(|o| !o.outline_closed);
        let mirrored_segment = |k: usize| {
            tool.mirrored()
                && half_open
                && tool.span_of_segment(k).is_some_and(|span| span.mirrored)
        };
        let faint = Stroke::new(1.2, theme::CURVE.gamma_multiply(0.45));
        // A Torno, and a half not ended on the line yet, show their other side reflected; a
        // finished half has it among its own samples.
        if let Some(outcome) = outcome
            && (tool.settings().kind == Kind::Lathe || (tool.mirrored() && !outcome.outline_closed))
        {
            let reflected: Vec<Pos2> = outcome
                .outline
                .iter()
                .filter_map(|c| {
                    let other = match tool.settings().line {
                        Line::Vertical => glam::Vec2::new(-c.x, c.y),
                        Line::Horizontal => glam::Vec2::new(c.x, -c.y),
                    };
                    tool.curve_world(other)
                        .and_then(|w| project(&self.camera, rect, w))
                })
                .collect();
            if reflected.len() > 1 {
                let mut run = reflected;
                if outcome.outline_closed {
                    run.push(run[0]);
                }
                painter.add(egui::Shape::dashed_line(&run, faint, 4., 4.));
            }
        }
        // The drawn line, red where it crosses itself or passes the axis.
        let red: std::collections::HashSet<usize> = outcome
            .map(|o| {
                // A crossing paints its whole span red, between the two clicked points: the
                // card's "trecho" is a span.
                let spans: std::collections::HashSet<usize> = o
                    .crossings
                    .iter()
                    .flatten()
                    .filter_map(|&k| o.spans.get(k).copied())
                    .collect();
                let mut red: std::collections::HashSet<usize> =
                    o.crossings.iter().flatten().copied().collect();
                red.extend(
                    o.spans
                        .iter()
                        .enumerate()
                        .filter(|(_, span)| spans.contains(span))
                        .map(|(k, _)| k),
                );
                let n = o.outline.len();
                for &sample in &o.across {
                    red.insert(sample);
                    if sample > 0 {
                        red.insert(sample - 1);
                    } else if o.outline_closed && n > 0 {
                        red.insert(n - 1);
                    }
                }
                red
            })
            .unwrap_or_default();
        let solid = Stroke::new(1.6, theme::CURVE);
        let wrong = Stroke::new(3., theme::CURVE_ERROR);
        for (k, a, b) in shown.segments() {
            if red.contains(&k) {
                painter.line_segment([a, b], wrong);
            } else if mirrored_segment(k) {
                painter.add(egui::Shape::dashed_line(&[a, b], faint, 4., 4.));
            } else {
                painter.line_segment([a, b], solid);
            }
        }
        // The samples: the very low-poly line the result is built with.
        let mut across = vec![false; shown.outline.len()];
        for &i in outcome.map_or(&[][..], |o| o.across.as_slice()) {
            if let Some(past) = across.get_mut(i) {
                *past = true;
            }
        }
        for (i, sample) in shown.outline.iter().enumerate() {
            let Some(sample) = sample else {
                continue;
            };
            if across[i] {
                painter.circle_filled(*sample, SAMPLE_RADIUS + 0.5, theme::CURVE_ERROR);
            } else if !(mirrored_segment(i) && (i == 0 || mirrored_segment(i - 1))) {
                painter.circle_filled(*sample, SAMPLE_RADIUS, theme::CURVE);
            }
        }
        // The rubber band from the last point to where a click puts the next one.
        if in_view
            && !tool.finished()
            && session.pointer.press.is_none()
            && session.pointer.hover == Some(Target::Plane)
            && let (Some(last), Some(pointer)) = (
                shown.points.last().copied().flatten(),
                ui.input(|i| i.pointer.hover_pos()),
            )
        {
            painter.add(egui::Shape::dashed_line(
                &[last, pointer],
                Stroke::new(1., Color32::WHITE.gamma_multiply(0.7)),
                3.,
                3.,
            ));
        }
        // The copies the mirror makes of the clicked points.
        if tool.mirrored() {
            for point in &tool.drawing.points {
                if on_line(tool, point.at) {
                    continue;
                }
                let other = tool.curve_point(point.at);
                let other = match tool.settings().line {
                    Line::Vertical => glam::Vec2::new(-other.x, other.y),
                    Line::Horizontal => glam::Vec2::new(other.x, -other.y),
                };
                if let Some(at) = tool
                    .curve_world(other)
                    .and_then(|w| project(&self.camera, rect, w))
                {
                    // The copy takes its point's shape: square for a Canto.
                    let stroke = Stroke::new(1.5, faint.color);
                    if point.corner {
                        painter.rect_stroke(
                            Rect::from_center_size(at, egui::Vec2::splat((POINT_RADIUS - 1.) * 2.)),
                            0.,
                            stroke,
                            StrokeKind::Middle,
                        );
                    } else {
                        painter.circle_stroke(at, POINT_RADIUS - 1., stroke);
                    }
                }
            }
        }
        // The clicked points.
        let hovered = match session.pointer.hover {
            Some(Target::Point(i)) => Some(i),
            _ => None,
        };
        let closing = hovered == Some(0) && gesture::can_close(tool);
        let open = !tool.finished();
        for (i, (point, at)) in tool.drawing.points.iter().zip(&shown.points).enumerate() {
            let Some(at) = *at else {
                continue;
            };
            if shown.line.is_some() && on_line(tool, point.at) {
                // A small tick across the line marks a point on it.
                let across = match tool.settings().line {
                    Line::Vertical => egui::vec2(8., 0.),
                    Line::Horizontal => egui::vec2(0., 8.),
                };
                painter.line_segment(
                    [at - across, at + across],
                    Stroke::new(1.5, theme::CURVE_LINE),
                );
            }
            let selected = tool.drawing.selected == Some(i);
            let (fill, stroke) = if selected {
                (theme::CURVE, Stroke::new(1.5, Color32::WHITE))
            } else {
                (theme::CURVE_POINT, Stroke::new(2., theme::CURVE))
            };
            let radius = if selected {
                POINT_RADIUS + 1.
            } else {
                POINT_RADIUS
            };
            if point.corner {
                painter.rect(
                    Rect::from_center_size(at, egui::Vec2::splat(radius * 2.)),
                    0.,
                    fill,
                    stroke,
                    StrokeKind::Middle,
                );
            } else {
                painter.circle(at, radius, fill, stroke);
            }
            if i == 0 && open && !tool.mirrored() && tool.drawing.points.len() >= 3 {
                // The first point closes the outline: a ring, bright under the pointer.
                let ring = if closing {
                    Stroke::new(2., theme::HIGHLIGHT)
                } else {
                    Stroke::new(1., theme::CURVE.gamma_multiply(0.6))
                };
                painter.circle_stroke(at, radius + 4., ring);
            } else if hovered == Some(i) {
                painter.circle_stroke(at, radius + 3., Stroke::new(1.5, Color32::WHITE));
            }
        }
        // Shift over the line: the "+" where the point goes in.
        if let Some(Target::Insert { at, .. }) = session.pointer.hover {
            let stroke = Stroke::new(1.5, Color32::WHITE);
            painter.circle_filled(at, 3., theme::CURVE);
            painter.line_segment([at - egui::vec2(7., 0.), at + egui::vec2(7., 0.)], stroke);
            painter.line_segment([at - egui::vec2(0., 7.), at + egui::vec2(0., 7.)], stroke);
        }
    }

    /// The result of the curve as the view's scene shows it: see-through while the camera is in
    /// the drawing's view, so the picture under the outline stays in sight; solid out of it.
    pub(crate) fn curve_view_candidate(&self) -> Option<Entity> {
        let mut entity = self.curve_candidate()?;
        if self.curve_in_view() {
            entity.material.color[3] = SEE_THROUGH;
        }
        Some(entity)
    }

    /// The edges of the see-through result, drawn over everything in `scene` (the view's).
    pub(crate) fn curve_ghost(&self, scene: &Scene) -> Option<oxy_render::Ghost> {
        if !self.curve_in_view() {
            return None;
        }
        let id = self.modeling.curve.as_ref()?.candidate.clone();
        let world = scene.world_matrix(&id).ok()?;
        Some(oxy_render::Ghost {
            piece: id,
            world,
            color: GHOST_EDGES,
        })
    }
}

/// The point `at` (plane coordinates) lies on the middle line or the axis.
fn on_line(tool: &CurveTool, at: glam::Vec2) -> bool {
    let size = oxy_core::geometry::curve::size(
        &tool.drawing.points.iter().map(|p| p.at).collect::<Vec<_>>(),
    );
    (tool.onto_line(at) - at).length() <= 1e-5 * size
}

/// Out of the drawing's view the line is drawn along the drawing only, a fifth longer at each
/// end, in plane coordinates.
fn line_extent(tool: &CurveTool) -> Option<[glam::Vec2; 2]> {
    let origin = tool.line_origin();
    let along = |p: glam::Vec2| match tool.settings().line {
        Line::Vertical => p.y,
        Line::Horizontal => p.x,
    };
    let values: Vec<f32> = tool.drawing.points.iter().map(|p| along(p.at)).collect();
    let (low, high) = values.iter().fold(None, |range: Option<(f32, f32)>, &v| {
        Some(range.map_or((v, v), |(low, high)| (low.min(v), high.max(v))))
    })?;
    let margin = ((high - low) * 0.2).max(0.05);
    let at = |v: f32| match tool.settings().line {
        Line::Vertical => glam::Vec2::new(origin.x, v),
        Line::Horizontal => glam::Vec2::new(v, origin.y),
    };
    Some([at(low - margin), at(high + margin)])
}

/// The tab of the line: "meio" or "eixo" with a double arrow across the line.
fn draw_tab(painter: &egui::Painter, tab: Rect, tool: &CurveTool, held: bool) {
    let fill = if held {
        theme::CURVE_TAB.gamma_multiply(1.4)
    } else {
        theme::CURVE_TAB
    };
    painter.rect(
        tab,
        4.,
        fill,
        Stroke::new(1., theme::CURVE_LINE),
        StrokeKind::Inside,
    );
    let ink = Color32::from_rgb(230, 238, 248);
    let stroke = Stroke::new(1.3, ink);
    // A double arrow across the line, the way it moves: sideways for a vertical one.
    let center = tab.left_center() + egui::vec2(12., 0.);
    let across = match tool.settings().line {
        Line::Vertical => egui::vec2(1., 0.),
        Line::Horizontal => egui::vec2(0., 1.),
    };
    let side = egui::vec2(across.y, across.x);
    let (a, b) = (center - across * 5., center + across * 5.);
    painter.line_segment([a, b], stroke);
    for (end, inward) in [(a, across), (b, -across)] {
        for wing in [side, -side] {
            painter.line_segment([end, end + inward * 2.5 + wing * 2.5], stroke);
        }
    }
    let label = if tool.settings().kind == Kind::Lathe {
        "eixo"
    } else {
        "meio"
    };
    painter.text(
        tab.center() + egui::vec2(7., 0.),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.),
        ink,
    );
}
