use super::*;
use oxy_core::studio::curve::{FLAT_DESTINATION, significant};

fn front() -> Frame {
    Frame::new(CameraView::Front, Vec3::ZERO, Origin::Camera)
}

/// The right half of a guitar body, top to bottom: seven clicks, the first and the last on the
/// middle line (the first a little off it, as a hand puts it).
const HALF: [[f32; 2]; 7] = [
    [0.004, 0.25],
    [0.08, 0.22],
    [0.15, 0.12],
    [0.10, 0.0],
    [0.19, -0.12],
    [0.14, -0.22],
    [0., -0.26],
];

fn guitar(segments: u32) -> CurveTool {
    let mut tool = CurveTool::new(Some(front()));
    let mut settings = *tool.settings();
    settings.mirror = true;
    settings.segments = segments;
    tool.set_settings(settings, None);
    for [x, y] in HALF {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
    tool
}

/// Faces and vertices of the result, and how many points its outline has.
fn counts(tool: &mut CurveTool) -> (usize, usize, usize) {
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    let placed = outcome.placed.as_ref().unwrap_or_else(|| {
        panic!("{:?} {:?}", outcome.error, outcome.waiting);
    });
    let data = placed.built.mesh.data();
    (
        placed.built.outline.len(),
        data.faces.len(),
        data.vertices.len(),
    )
}

#[test]
fn the_guitar_half_closes_on_the_middle_line_and_gives_the_walkthrough_counts() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    // The first click went onto the line, and the last one on it ended the half.
    assert_eq!(tool.drawing.points[0].at, Vec2::new(0., 0.25));
    assert!(tool.drawing.closed && tool.finished());
    assert_eq!(tool.add_point(Vec2::new(0.3, 0.)).map_err(|_| ()), Err(()));
    // 7 clicks are 12 control points mirrored, 36 points in the outline: two caps of 36
    // corners and 36 wall quads.
    assert_eq!(counts(&mut tool), (36, 38, 72));
    for (segments, expected) in [(2, (24, 26, 48)), (4, (48, 50, 96))] {
        let mut settings = *tool.settings();
        settings.segments = segments;
        tool.set_settings(settings, None);
        assert_eq!(counts(&mut tool), expected, "{segments} segments");
    }
    // The thickness came when the half closed: a fifth of its narrower side, 0,38 m.
    assert!(
        (tool.thickness() - 0.076).abs() < 1e-6,
        "{}",
        tool.thickness()
    );
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    let size = outcome.placed.as_ref().unwrap().built.size;
    assert!((size.z - 0.076).abs() < 1e-5, "{size}");
    assert!(
        (size.x - 0.38).abs() < 0.01 && (size.y - 0.51).abs() < 0.01,
        "{size}"
    );
    assert_eq!(
        measures(Vec3::new(0.48, 0.36, 0.07)),
        "Medidas: 0,48 × 0,36 × 0,07 m"
    );
}

#[test]
fn the_result_is_built_once_per_change() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    let first = tool
        .refresh(Some(Mat4::IDENTITY))
        .placed
        .as_ref()
        .unwrap()
        .built
        .mesh
        .revision();
    let again = tool
        .refresh(Some(Mat4::IDENTITY))
        .placed
        .as_ref()
        .unwrap()
        .built
        .mesh
        .revision();
    assert_eq!(first, again, "nothing changed, nothing was built");
    // Another parent, or a change of the curve, builds again.
    let moved = Mat4::from_translation(Vec3::X);
    let other = tool
        .refresh(Some(moved))
        .placed
        .as_ref()
        .unwrap()
        .built
        .mesh
        .revision();
    assert_ne!(first, other);
    tool.toggle_corner(3);
    assert!(
        tool.outcome().is_none(),
        "the old result is not this state's"
    );
    let corner = tool
        .refresh(Some(moved))
        .placed
        .as_ref()
        .unwrap()
        .built
        .mesh
        .revision();
    assert_ne!(other, corner);
}

#[test]
fn each_edit_is_a_step_of_the_tool_and_ctrl_z_takes_them_back_one_by_one() {
    let mut tool = CurveTool::new(Some(front()));
    assert_eq!(tool.undo(), Undone::Empty);
    for at in [Vec2::ZERO, Vec2::new(1., 0.), Vec2::new(0.5, 1.)] {
        tool.add_point(at).unwrap();
    }
    assert!(tool.close());
    let closed = tool.drawing.clone();
    assert!(
        closed.settings.thickness.is_some(),
        "closing set the thickness"
    );
    assert_eq!(tool.undo(), Undone::Step);
    assert!(!tool.drawing.closed && tool.drawing.points.len() == 3);
    assert!(tool.redo());
    assert_eq!(tool.drawing, closed);
    // The closing, then each point, newest first.
    for left in [3, 2, 1, 0] {
        assert_eq!(tool.undo(), Undone::Step);
        assert_eq!(tool.drawing.points.len(), left);
        assert!(!tool.drawing.closed);
    }
    assert_eq!(tool.undo(), Undone::Empty);
    // A new edit drops what could be redone.
    tool.add_point(Vec2::ZERO).unwrap();
    assert!(!tool.redo());
}

#[test]
fn a_field_dragged_or_typed_is_one_step_until_it_is_let_go() {
    let mut tool = CurveTool::new(Some(front()));
    let mut settings = *tool.settings();
    for thickness in [0.1, 0.2, 0.3] {
        settings.thickness = Some(thickness);
        tool.set_settings(settings, Some(Field::Thickness));
        tool.keep_field(Some(Field::Thickness));
    }
    tool.keep_field(None);
    settings.thickness = Some(0.4);
    tool.set_settings(settings, Some(Field::Thickness));
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.settings().thickness, Some(0.3));
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.settings().thickness, None);
    assert_eq!(tool.undo(), Undone::Empty);
}

#[test]
fn a_dragged_point_moves_as_one_step_and_esc_puts_it_back() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    let before = tool.drawing.clone();
    assert!(tool.begin_drag(3));
    tool.drag_to(Vec2::new(0.08, 0.01));
    tool.drag_to(Vec2::new(0.07, 0.02));
    // Ctrl+Z during the drag only lets go of it.
    assert_eq!(tool.undo(), Undone::Drag);
    assert_eq!(tool.drawing.points, before.points);
    assert!(tool.begin_drag(3));
    tool.drag_to(Vec2::new(0.07, 0.02));
    tool.end_drag();
    assert_eq!(tool.drawing.points[3].at, Vec2::new(0.07, 0.02));
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.drawing.points, before.points);
    // An end of a mirrored half stays on the middle line.
    assert!(tool.begin_drag(0));
    tool.drag_to(Vec2::new(0.05, 0.3));
    assert_eq!(tool.drawing.points[0].at, Vec2::new(0., 0.3));
    assert!(tool.cancel_drag());
}

#[test]
fn removing_a_point_reopens_what_can_no_longer_be_closed() {
    let mut tool = CurveTool::new(Some(front()));
    for at in [Vec2::ZERO, Vec2::new(1., 0.), Vec2::new(0.5, 1.)] {
        tool.add_point(at).unwrap();
    }
    assert!(tool.close());
    tool.select_point(Some(1));
    assert!(tool.remove_selected_or_last());
    assert!(!tool.drawing.closed && tool.drawing.points.len() == 2);
    assert_eq!(tool.drawing.selected, Some(0));
    // A mirrored half whose end on the line goes is open again.
    let mut half = guitar(DEFAULT_SEGMENTS);
    half.select_point(None);
    assert!(half.remove_selected_or_last());
    assert!(!half.drawing.closed);
    assert_eq!(half.add_point(Vec2::new(0.001, -0.3)), Ok(()));
    assert!(
        !half.drawing.closed,
        "a point off the line goes on the half"
    );
}

#[test]
fn a_point_can_be_put_in_the_middle_of_a_span_on_either_side_of_the_mirror() {
    let mut tool = guitar(1);
    tool.refresh(Some(Mat4::IDENTITY));
    // One segment a span: sample k starts span k of the twelve mirrored points.
    assert_eq!(
        tool.span_of_segment(2),
        Some(Span {
            after: 2,
            mirrored: false
        })
    );
    // The span from the bottom point back up the left side is the half's last span.
    assert_eq!(
        tool.span_of_segment(6),
        Some(Span {
            after: 5,
            mirrored: true
        })
    );
    assert_eq!(
        tool.span_of_segment(11),
        Some(Span {
            after: 0,
            mirrored: true
        })
    );
    tool.insert_point(2, Vec2::new(0.13, 0.06)).unwrap();
    assert_eq!(tool.drawing.points.len(), 8);
    assert_eq!(tool.drawing.selected, Some(3));
    assert_eq!(counts(&mut tool).1, 16, "14 points around, two caps");
}

#[test]
fn the_switch_of_corner_acts_on_the_selected_point() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    tool.select_point(Some(3));
    assert!(tool.toggle_selected_corner());
    assert!(tool.drawing.points[3].corner);
    tool.select_point(None);
    assert!(!tool.toggle_selected_corner());
    assert_eq!(tool.undo(), Undone::Step);
    assert!(!tool.drawing.points[3].corner);
}

#[test]
fn segments_sides_rings_and_thickness_stay_within_what_the_core_takes() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    let mut settings = *tool.settings();
    for (asked, kept) in [(0, 1), (17, MAX_SEGMENTS), (16, 16)] {
        settings.segments = asked;
        tool.set_settings(settings, None);
        assert_eq!(tool.settings().segments, kept);
    }
    settings.segments = DEFAULT_SEGMENTS;
    settings.fill_rings = true;
    for (asked, kept) in [(0, 1), (9, MAX_RINGS), (2, 2)] {
        settings.rings = asked;
        tool.set_settings(settings, None);
        assert_eq!(tool.settings().rings, kept);
    }
    // Two rings: each cap is two rows of 36 quads and a face in the middle.
    assert_eq!(counts(&mut tool), (36, 2 * (2 * 36 + 1) + 36, 2 * 3 * 36));
    for (asked, kept) in [(2, MIN_SIDES), (65, MAX_SIDES)] {
        settings.sides = asked;
        tool.set_settings(settings, None);
        assert_eq!(tool.settings().sides, kept);
    }
    settings.thickness = Some(500.);
    tool.set_settings(settings, None);
    assert_eq!(tool.settings().thickness, Some(MAX_THICKNESS));
}

#[test]
fn a_plate_thinner_than_its_tolerance_is_one_face_and_says_so() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    let mut settings = *tool.settings();
    settings.thickness = Some(1e-9);
    tool.set_settings(settings, None);
    assert_eq!(counts(&mut tool).1, 1);
    assert!(tool.outcome().unwrap().thin);
    settings.thickness = Some(0.);
    tool.set_settings(settings, None);
    tool.refresh(Some(Mat4::IDENTITY));
    assert!(
        !tool.outcome().unwrap().thin,
        "zero is asked for, not too small"
    );
}

/// A vase profile from the axis up: five clicks, the second a corner.
fn vase() -> CurveTool {
    let mut tool = CurveTool::new(Some(front()));
    let mut settings = *tool.settings();
    settings.kind = Kind::Lathe;
    tool.set_settings(settings, None);
    for [x, y] in [
        [0., 0.],
        [0.1, 0.02],
        [0.12, 0.15],
        [0.07, 0.3],
        [0.09, 0.4],
    ] {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
    tool.toggle_corner(1);
    tool
}

#[test]
fn the_vase_has_the_counts_of_the_walkthrough_and_an_open_mouth() {
    let mut tool = vase();
    // 4 spans of 3 segments: 13 samples, one pole. V = 8·12 + 1, F = 8·12.
    assert_eq!(counts(&mut tool), (13, 96, 97));
    let mesh = &tool.outcome().unwrap().placed.as_ref().unwrap().built.mesh;
    let mut uses = std::collections::HashMap::new();
    for face in &mesh.data().faces {
        let n = face.corners.len();
        for i in 0..n {
            let (a, b) = (face.corners[i].vertex, face.corners[(i + 1) % n].vertex);
            *uses.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    assert_eq!(uses.values().filter(|&&n| n == 1).count(), 8);
    // Only the top end is off the axis: its cap is "em cima", and the card says the rest.
    assert_eq!(tool.ends(), [None, Some(End { low: false })]);
    let label = cap_label(End { low: false }, Line::Vertical);
    assert_eq!(label, "Tampar em cima");
    assert_eq!(
        ends_hint(tool.ends_on_axis(), [false, false], Line::Vertical).unwrap(),
        "Embaixo o perfil toca o eixo e fecha sozinho. Em cima fica a boca aberta: para ver o \
         lado de dentro, use Dar espessura depois."
    );
    let mut settings = *tool.settings();
    settings.cap_high = true;
    tool.set_settings(settings, None);
    assert_eq!(counts(&mut tool).1, 97);
    assert_eq!(
        ends_hint(tool.ends_on_axis(), [false, true], Line::Vertical).unwrap(),
        "Embaixo o perfil toca o eixo e fecha sozinho."
    );
}

#[test]
fn caps_are_named_by_where_the_ends_are_never_by_the_order_of_the_clicks() {
    // Drawn from the top down: the first click is the upper end.
    let mut tool = CurveTool::new(Some(front()));
    let mut settings = *tool.settings();
    settings.kind = Kind::Lathe;
    tool.set_settings(settings, None);
    for [x, y] in [[0.1, 0.4], [0.12, 0.2], [0.1, 0.]] {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
    assert_eq!(
        tool.ends(),
        [Some(End { low: false }), Some(End { low: true })]
    );
    settings.cap_high = true;
    tool.set_settings(settings, None);
    let Shape::Lathe(lathe) = tool.core_shape() else {
        panic!("a lathe")
    };
    assert!(
        lathe.cap_first && !lathe.cap_last,
        "the top is the first click"
    );
    // On a horizontal axis the ends are on the left and on the right.
    for (end, label) in [(true, "Tampar à esquerda"), (false, "Tampar à direita")] {
        assert_eq!(cap_label(End { low: end }, Line::Horizontal), label);
    }
    assert_eq!(
        half_labels(Line::Horizontal),
        ["Usar a metade de cima", "Usar a de baixo"]
    );
    assert_eq!(
        half_labels(Line::Vertical),
        ["Usar a metade da direita", "Usar a da esquerda"]
    );
}

#[test]
fn a_whole_silhouette_across_the_axis_offers_its_halves() {
    let mut tool = CurveTool::new(Some(front()));
    let mut settings = *tool.settings();
    settings.kind = Kind::Lathe;
    tool.set_settings(settings, None);
    for [x, y] in [[-0.1, 0.1], [-0.12, -0.1], [0.12, -0.1], [0.1, 0.1]] {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
    assert!(tool.close());
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    assert_eq!(
        outcome.error.as_deref(),
        Some("O perfil fechado passa dos dois lados do eixo.")
    );
    assert_eq!(outcome.halves, [true, true]);
    assert!(
        !outcome.across.is_empty(),
        "the samples past the axis show red"
    );
    tool.use_half(Half::Positive).unwrap();
    assert!(!tool.drawing.closed && tool.drawing.ended);
    let points = &tool.drawing.points;
    assert_eq!(points.first().unwrap().at.x, 0.);
    assert_eq!(points.last().unwrap().at.x, 0.);
    assert!(points.iter().all(|p| p.at.x >= 0.));
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    assert!(outcome.placed.is_some(), "{:?}", outcome.error);
    // The silhouette comes back with one Ctrl+Z.
    assert_eq!(tool.undo(), Undone::Step);
    assert!(tool.drawing.closed);
}

#[test]
fn the_axis_moves_under_a_profile_and_the_middle_line_takes_only_the_ends_of_the_half() {
    let mut tool = vase();
    let before: Vec<Vec2> = tool.drawing.points.iter().map(|p| p.at).collect();
    let mut settings = *tool.settings();
    settings.axis_offset = -0.05;
    tool.set_settings(settings, Some(Field::Offset));
    // The profile stays where it was drawn; seen from the axis it is wider.
    let after: Vec<Vec2> = tool.drawing.points.iter().map(|p| p.at).collect();
    assert_eq!(before, after);
    assert_eq!(tool.core_curve().points[0].at, Vec2::new(0.05, 0.));
    // The traced half stays on its picture (C3); only its ends follow the line, so it still
    // closes there.
    let mut half = guitar(DEFAULT_SEGMENTS);
    let before: Vec<Vec2> = half.drawing.points.iter().map(|p| p.at).collect();
    let mut settings = *half.settings();
    settings.axis_offset = -0.02;
    half.set_settings(settings, Some(Field::Offset));
    let after: Vec<Vec2> = half.drawing.points.iter().map(|p| p.at).collect();
    assert_eq!(after[0], Vec2::new(-0.02, 0.25));
    assert_eq!(after[6], Vec2::new(-0.02, -0.26));
    assert_eq!(after[1..6], before[1..6]);
    assert!(half.drawing.closed);
    assert_eq!(counts(&mut half), (36, 38, 72));
}

#[test]
fn metade_espelhada_keeps_the_drawn_side_and_off_gives_the_whole_outline() {
    let mut tool = CurveTool::new(Some(front()));
    for [x, y] in [[0.01, 0.2], [0.2, 0.], [0.01, -0.2], [-0.1, 0.]] {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
    assert_eq!(tool.set_mirror(true), 1);
    let points: Vec<Vec2> = tool.drawing.points.iter().map(|p| p.at).collect();
    assert_eq!(points[0], Vec2::new(0., 0.2));
    assert_eq!(points.len(), 3);
    assert!(!tool.drawing.closed, "the last point is not on the line");
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.drawing.points.len(), 4);
    let mut half = guitar(DEFAULT_SEGMENTS);
    assert_eq!(half.set_mirror(false), 0);
    assert_eq!(half.drawing.points.len(), 12);
    assert!(half.drawing.closed);
    assert_eq!(counts(&mut half), (36, 38, 72));
}

#[test]
fn reopening_the_last_curve_brings_back_its_points_values_and_plane() {
    let mut tool = guitar(4);
    let mut settings = *tool.settings();
    settings.side = Side::Back;
    tool.set_settings(settings, None);
    tool.select_point(Some(2));
    let memory = tool.memory().unwrap();
    let mut again = CurveTool::from_memory(&memory);
    assert_eq!(again.frame(), tool.frame());
    assert_eq!(again.drawing.points, tool.drawing.points);
    assert_eq!(again.settings(), tool.settings());
    assert_eq!(again.drawing.selected, None);
    assert_eq!(counts(&mut again), counts(&mut tool));
    // Its own undo starts empty.
    assert_eq!(again.undo(), Undone::Empty);
}

#[test]
fn the_plane_is_fixed_once_the_first_point_is_down() {
    let mut tool = CurveTool::new(None);
    assert_eq!(
        tool.refresh(Some(Mat4::IDENTITY)).waiting.as_deref(),
        Some("Clique na vista para pôr o primeiro ponto.")
    );
    let side = Frame::new(CameraView::Right, Vec3::new(0., 1., 0.), Origin::Piece);
    assert!(tool.offer_frame(side));
    assert!(
        tool.offer_frame(front()),
        "no point yet: the plane follows the view"
    );
    tool.add_point(Vec2::new(0.1, 0.1)).unwrap();
    assert!(!tool.offer_frame(side));
    assert_eq!(tool.frame(), Some(front()));
    let world = tool.curve_world(tool.core_curve().points[0].at).unwrap();
    assert_eq!(world, Vec3::new(0.1, 0.1, 0.));
    assert_eq!(front().plane_point(world), Vec2::new(0.1, 0.1));
    // A side view draws on its own axes: right is -Z and the plane faces +X.
    assert_eq!(side.normal, Vec3::X);
    assert_eq!(side.world_point(Vec2::new(1., 0.)), Vec3::new(0., 1., -1.));
}

#[test]
fn the_grid_snap_is_off_unless_the_card_turns_it_on_and_alt_always_suspends_it() {
    let frame = Frame::new(CameraView::Front, Vec3::new(0.1, 0., 0.), Origin::Reference);
    let mut tool = CurveTool::new(Some(frame));
    let at = Vec2::new(0.2, 0.3);
    assert_eq!(tool.snapped(at, false, 0.25), at);
    let mut settings = *tool.settings();
    settings.snap_grid = true;
    tool.set_settings(settings, None);
    // On the world grid: x = 0,1 + 0,2 rounds to 0,25 in the world.
    let snapped = tool.snapped(at, false, 0.25);
    assert!((snapped - Vec2::new(0.15, 0.25)).abs().max_element() < 1e-6);
    assert_eq!(tool.snapped(at, true, 0.25), at);
}

#[test]
fn while_drawing_the_card_says_what_to_do_next_not_an_error() {
    let mut tool = CurveTool::new(Some(front()));
    tool.add_point(Vec2::ZERO).unwrap();
    tool.add_point(Vec2::X).unwrap();
    tool.add_point(Vec2::Y).unwrap();
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    assert_eq!(
        outcome.waiting.as_deref(),
        Some("3 pontos · clique no primeiro ponto para fechar")
    );
    assert!(outcome.error.is_none() && outcome.placed.is_none());
    let mut half = CurveTool::new(Some(front()));
    let mut settings = *half.settings();
    settings.mirror = true;
    half.set_settings(settings, None);
    half.add_point(Vec2::new(0.1, 0.2)).unwrap();
    assert_eq!(
        half.refresh(Some(Mat4::IDENTITY)).waiting.as_deref(),
        Some("1 ponto · termine na linha do meio")
    );
    // A crossing is an error, with the crossing segments for the overlay.
    let mut cross = CurveTool::new(Some(front()));
    for at in [[0., 0.], [1., 1.], [1., 0.], [0., 1.]] {
        cross.add_point(Vec2::from(at)).unwrap();
    }
    assert!(cross.close());
    let outcome = cross.refresh(Some(Mat4::IDENTITY));
    assert_eq!(
        outcome.error.as_deref(),
        Some("O contorno cruza ou toca a si mesmo; mova ou tire um ponto.")
    );
    assert!(!outcome.crossings.is_empty());
    // A parent with no inverse refuses in the core's words.
    assert_eq!(
        guitar(3).refresh(Some(Mat4::ZERO)).error.as_deref(),
        Some(FLAT_DESTINATION)
    );
}

#[test]
fn the_thickness_default_is_a_fifth_of_the_smaller_side_in_two_digits() {
    assert_eq!(significant(0.0764), 0.076);
    assert_eq!(significant(1.234), 1.2);
    assert_eq!(significant(0.), 0.);
    assert!((significant(123.4) - 120.).abs() < 1e-4);
}

#[test]
fn the_256th_point_is_the_last() {
    let mut tool = CurveTool::new(Some(front()));
    for i in 0..MAX_POINTS {
        tool.add_point(Vec2::new(i as f32 * 0.01, (i % 2) as f32 * 0.01))
            .unwrap();
    }
    assert_eq!(
        tool.add_point(Vec2::new(10., 10.)),
        Err(core::TOO_MANY_POINTS.into())
    );
}

#[test]
fn an_edit_while_a_point_is_dragged_changes_nothing_and_the_drag_stays_one_step() {
    let mut tool = CurveTool::new(Some(front()));
    for at in [Vec2::ZERO, Vec2::new(1., 0.), Vec2::new(0.5, 1.)] {
        tool.add_point(at).unwrap();
    }
    let before = tool.drawing.clone();
    assert!(tool.begin_drag(1));
    tool.drag_to(Vec2::new(2., -1.));
    // V, Backspace, a card value: refused while the point is held.
    assert!(!tool.toggle_selected_corner());
    assert!(!tool.remove_selected_or_last());
    let mut settings = *tool.settings();
    settings.segments = 5;
    assert!(!tool.set_settings(settings, None));
    tool.drag_to(Vec2::new(3., -1.));
    tool.end_drag();
    // One undo is the whole drag, the next one the last point.
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.drawing.points, before.points);
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.drawing.points.len(), 2);
}

#[test]
fn an_undo_of_every_point_and_its_redo_keep_the_plane_they_were_drawn_on() {
    let mut tool = CurveTool::new(Some(front()));
    tool.add_point(Vec2::new(0.1, 0.2)).unwrap();
    tool.add_point(Vec2::new(0.3, 0.2)).unwrap();
    let world = tool.frame().unwrap().world_point(tool.drawing.points[0].at);
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.undo(), Undone::Step);
    // Empty, the plane follows the view again: Alt+3 and a pan.
    let side = Frame::new(CameraView::Right, Vec3::new(5., 0., 0.), Origin::Camera);
    assert!(tool.offer_frame(side));
    assert!(tool.redo() && tool.redo());
    assert_eq!(tool.frame(), Some(front()));
    let again = tool.frame().unwrap().world_point(tool.drawing.points[0].at);
    assert_eq!(again, world);
}

#[test]
fn memory_after_an_undo_of_every_point_is_the_drawing_before_the_undoing() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    assert!(CurveTool::new(Some(front())).memory().is_none());
    while tool.undo() == Undone::Step {}
    assert!(tool.drawing.points.is_empty());
    let memory = tool.memory().unwrap();
    assert_eq!(memory.drawing.points.len(), HALF.len());
    assert!(memory.drawing.closed && memory.drawing.settings.mirror);
}

#[test]
fn turning_the_middle_line_of_a_finished_half_checks_the_half_again() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    let mut settings = *tool.settings();
    settings.line = Line::Horizontal;
    tool.set_settings(settings, None);
    // The first point goes onto the new line; the last one is off it, so the half goes on.
    assert_eq!(tool.drawing.points[0].at, Vec2::new(0., 0.));
    assert!(!tool.drawing.closed && !tool.finished());
    assert!(tool.add_point(Vec2::new(-0.2, -0.1)).is_ok());
    // Back across the old way, both ends are on the line again: the half is whole.
    let mut tool = guitar(DEFAULT_SEGMENTS);
    settings = *tool.settings();
    settings.line = Line::Horizontal;
    tool.set_settings(settings, None);
    settings.line = Line::Vertical;
    tool.set_settings(settings, None);
    assert!(tool.drawing.closed && tool.finished());
    // Ctrl+Z brings back the half as it was drawn.
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(counts(&mut tool), (36, 38, 72));
}

#[test]
fn a_finished_half_turned_into_a_torno_is_a_profile_with_its_ends_on_the_axis() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    let mut settings = *tool.settings();
    settings.kind = Kind::Lathe;
    tool.set_settings(settings, None);
    assert!(!tool.core_curve().closed && tool.drawing.ended);
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    assert!(outcome.placed.is_some(), "{:?}", outcome.error);
    assert_eq!(outcome.halves, [false, false]);
    // And back: the half again, closed on the middle line.
    settings.kind = Kind::Plate;
    tool.set_settings(settings, None);
    assert!(tool.drawing.closed && !tool.drawing.ended);
    assert_eq!(counts(&mut tool), (36, 38, 72));
}

#[test]
fn an_ended_profile_switched_to_placa_can_still_be_closed() {
    let mut tool = CurveTool::new(Some(front()));
    let mut settings = *tool.settings();
    settings.kind = Kind::Lathe;
    tool.set_settings(settings, None);
    for [x, y] in [[0.1, 0.], [0.3, 0.1], [0.3, 0.4], [0.1, 0.5]] {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
    assert!(tool.end());
    settings.kind = Kind::Plate;
    tool.set_settings(settings, None);
    assert!(!tool.finished());
    assert!(tool.close());
    assert!(tool.refresh(Some(Mat4::IDENTITY)).placed.is_some());
}

#[test]
fn a_half_not_ended_on_the_line_shows_the_smooth_line_it_has_so_far() {
    let mut tool = CurveTool::new(Some(front()));
    let mut settings = *tool.settings();
    settings.mirror = true;
    tool.set_settings(settings, None);
    for [x, y] in [[0., 0.25], [0.08, 0.22], [0.15, 0.12], [0.10, 0.]] {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    assert_eq!(outcome.outline.len(), 3 * DEFAULT_SEGMENTS as usize + 1);
    assert!(!outcome.outline_closed);
    assert_eq!(outcome.spans.len(), outcome.outline.len());
    assert!(outcome.waiting.is_some() && outcome.placed.is_none());
    // Every segment is of the drawn half, so Shift+click puts the point there.
    for segment in 0..outcome.outline.len() - 1 {
        assert_eq!(
            tool.span_of_segment(segment).map(|s| s.mirrored),
            Some(false)
        );
    }
}

#[test]
fn a_torno_paints_red_what_the_lathe_refuses_as_past_the_axis() {
    let mut tool = CurveTool::new(Some(front()));
    let mut settings = *tool.settings();
    settings.kind = Kind::Lathe;
    tool.set_settings(settings, None);
    for [x, y] in [[0., 0.], [0.0153, 0.157], [0.308, 0.422]] {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    let error = outcome.error.clone().unwrap_or_default();
    assert!(error.contains("passa do eixo"), "{error}");
    assert!(!outcome.across.is_empty(), "the refused span shows red");
}

#[test]
fn a_torno_too_big_for_a_mesh_is_refused_before_it_is_built() {
    let mut tool = CurveTool::new(Some(front()));
    let mut settings = *tool.settings();
    settings.kind = Kind::Lathe;
    settings.segments = MAX_SEGMENTS;
    settings.sides = MAX_SIDES;
    tool.set_settings(settings, None);
    for i in 0..200 {
        let y = i as f32 * 0.01;
        tool.add_point(Vec2::new(0.2 + 0.02 * (i % 2) as f32, y))
            .unwrap();
    }
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    assert_eq!(
        outcome.error.as_deref(),
        Some("Limite de 200.000 faces por malha.")
    );
}

#[test]
fn while_held_after_a_slow_build_only_the_line_follows_until_the_release() {
    let mut tool = guitar(DEFAULT_SEGMENTS);
    let mesh = |tool: &CurveTool| {
        tool.outcome()
            .and_then(|o| o.placed.as_ref())
            .map(|p| p.built.mesh.revision())
    };
    tool.refresh(Some(Mat4::IDENTITY));
    let built = mesh(&tool);
    tool.slow = true;
    assert!(tool.begin_drag(3));
    let line = tool.refresh(Some(Mat4::IDENTITY)).outline.clone();
    tool.drag_to(Vec2::new(0.07, 0.02));
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    assert!(outcome.stale);
    assert_ne!(outcome.outline, line, "the line follows the point");
    assert_eq!(mesh(&tool), built, "the result waits");
    tool.end_drag();
    let outcome = tool.refresh(Some(Mat4::IDENTITY));
    assert!(!outcome.stale);
    assert_ne!(mesh(&tool), built, "built again on the release");
    // Not slow, a drag builds at every move.
    tool.slow = false;
    assert!(tool.begin_drag(3));
    tool.drag_to(Vec2::new(0.08, 0.02));
    assert!(!tool.refresh(Some(Mat4::IDENTITY)).stale);
    tool.end_drag();
}

#[test]
fn metade_espelhada_says_first_how_many_points_it_would_take_away() {
    let mut tool = CurveTool::new(Some(front()));
    for [x, y] in [[0.01, 0.2], [0.2, 0.], [0.01, -0.2], [-0.1, 0.]] {
        tool.add_point(Vec2::new(x, y)).unwrap();
    }
    assert_eq!(tool.mirror_removes(), 1);
    assert_eq!(tool.drawing.points.len(), 4, "asking takes nothing away");
    assert_eq!(tool.set_mirror(true), 1);
    assert_eq!(tool.mirror_removes(), 0);
}

#[test]
fn a_point_on_the_last_one_is_told_apart_as_the_core_does() {
    let mut tool = CurveTool::new(Some(front()));
    assert!(!tool.repeats_last(Vec2::ZERO));
    tool.add_point(Vec2::new(0.5, 0.5)).unwrap();
    assert!(tool.repeats_last(Vec2::new(0.5, 0.5)));
    assert!(!tool.repeats_last(Vec2::new(0.51, 0.5)));
}
