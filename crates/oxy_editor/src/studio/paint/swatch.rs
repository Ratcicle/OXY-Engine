//! A colour square, with a checkerboard under what is translucent.
use egui::{Color32, Pos2, Rect, Vec2};

/// How round a colour square is.
const SWATCH_RADIUS: f32 = 4.;
/// Side of a square of the checkerboard behind a translucent colour.
const CHECK: f32 = 6.;

/// What of a convex outline lies on the `side` of `limit` along `axis`, in its order.
fn keep_side(outline: &[Pos2], axis: usize, limit: f32, side: f32) -> Vec<Pos2> {
    let mut kept = Vec::with_capacity(outline.len() + 1);
    for (index, &from) in outline.iter().enumerate() {
        let to = outline[(index + 1) % outline.len()];
        let (before, after) = ((from[axis] - limit) * side, (to[axis] - limit) * side);
        if before >= 0. {
            kept.push(from);
        }
        if (before >= 0.) != (after >= 0.) {
            kept.push(from.lerp(to, before / (before - after)));
        }
    }
    kept
}

/// The outlines of the light squares of the checkerboard behind a translucent colour, clockwise,
/// cut by the rounded edge of the swatch: egui limits the rounding of a rectangle to half its
/// side, too little for squares this small. The whole squares sit in the middle.
fn swatch_light_checks(rect: Rect) -> Vec<Vec<Pos2>> {
    const ARC_STEPS: usize = 6;
    use std::f32::consts::{FRAC_PI_2, PI};
    let inner = rect.shrink(SWATCH_RADIUS);
    let edge: Vec<Pos2> = [
        inner.left_top(),
        inner.right_top(),
        inner.right_bottom(),
        inner.left_bottom(),
    ]
    .into_iter()
    .enumerate()
    .flat_map(|(corner, center)| {
        (0..=ARC_STEPS).map(move |step| {
            let quarters = corner as f32 + step as f32 / ARC_STEPS as f32;
            center + Vec2::angled(PI + quarters * FRAC_PI_2) * SWATCH_RADIUS
        })
    })
    .collect();
    let start =
        rect.min + Vec2::new(rect.width().round() % CHECK, rect.height().round() % CHECK) * 0.5;
    let mut outlines = Vec::new();
    for y in -1..=(rect.height() / CHECK) as i32 {
        for x in -1..=(rect.width() / CHECK) as i32 {
            if (x + y).rem_euclid(2) == 0 {
                continue;
            }
            let square = Rect::from_min_size(
                start + Vec2::new(x as f32, y as f32) * CHECK,
                Vec2::splat(CHECK),
            );
            let shown = square.intersect(rect);
            if shown.width() < 0.01 || shown.height() < 0.01 {
                continue;
            }
            let sides = [
                (0, square.left(), 1.),
                (0, square.right(), -1.),
                (1, square.top(), 1.),
                (1, square.bottom(), -1.),
            ];
            outlines.push(
                sides
                    .into_iter()
                    .fold(edge.clone(), |outline, (axis, limit, side)| {
                        keep_side(&outline, axis, limit, side)
                    }),
            );
        }
    }
    outlines
}

/// Colour square; transparency shows over a checkerboard.
pub(super) fn paint_swatch(painter: &egui::Painter, rect: Rect, color: [u8; 4], highlight: bool) {
    if color[3] < 255 {
        painter.rect_filled(rect, SWATCH_RADIUS, Color32::from_gray(90));
        for outline in swatch_light_checks(rect) {
            painter.add(egui::Shape::convex_polygon(
                outline,
                Color32::from_gray(138),
                egui::Stroke::NONE,
            ));
        }
    }
    painter.rect_filled(
        rect,
        SWATCH_RADIUS,
        Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]),
    );
    painter.rect_stroke(
        rect,
        SWATCH_RADIUS,
        egui::Stroke::new(
            if highlight { 2. } else { 1. },
            if highlight {
                crate::theme::ACCENT_BRIGHT
            } else {
                Color32::from_gray(86)
            },
        ),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_transparent_swatch_is_a_checkerboard_of_six_points_inside_its_rounding() {
        // Three whole squares across, inside a border of two points.
        let rect = Rect::from_min_size(Pos2::new(30.25, 40.5), Vec2::splat(22.));
        let lights = swatch_light_checks(rect);
        assert_eq!(lights.len(), 12, "the light half of five rows of five, cut");
        let inside = |p: Pos2| {
            let beyond = (p - rect.center()).abs() - (rect.size() * 0.5 - Vec2::splat(4.));
            beyond.max(Vec2::ZERO).length() <= 4.001
        };
        assert!(lights.iter().flatten().all(|p| inside(*p)));
        let bounds = |outline: &Vec<Pos2>| Rect::from_points(outline);
        // Dark at the top left of the whole squares, then light and six points wide.
        let in_light = |p: Pos2| lights.iter().any(|o| bounds(o).contains(p));
        assert!(!in_light(rect.min + Vec2::splat(5.)));
        assert!(in_light(rect.min + Vec2::new(11., 5.)));
        let whole = lights
            .iter()
            .map(bounds)
            .find(|b| b.contains(rect.min + Vec2::new(11., 5.)))
            .unwrap();
        assert!((whole.min - (rect.min + Vec2::new(8., 2.))).length() < 1e-3);
        assert!((whole.size() - Vec2::splat(6.)).length() < 1e-3);
        // A swatch of eighteen points is three whole squares across, with no others.
        let small = Rect::from_min_size(Pos2::new(8., 9.), Vec2::splat(18.));
        assert_eq!(swatch_light_checks(small).len(), 4);
        // The palette's swatch keeps every square inside its rounding too.
        let palette = Rect::from_min_size(Pos2::new(3., 7.), Vec2::splat(31.));
        let inside = |p: Pos2| {
            let beyond = (p - palette.center()).abs() - (palette.size() * 0.5 - Vec2::splat(4.));
            beyond.max(Vec2::ZERO).length() <= 4.001
        };
        let lights = swatch_light_checks(palette);
        assert!(!lights.is_empty());
        assert!(lights.iter().flatten().all(|p| inside(*p)));
    }
}
