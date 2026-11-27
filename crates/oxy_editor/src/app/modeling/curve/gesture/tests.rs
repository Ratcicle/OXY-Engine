use super::super::tool::{Frame, Kind, Origin, Undone};
use super::*;
use glam::{Mat4, Vec3};
use oxy_core::geometry::curve::{MAX_POINTS, TOO_MANY_POINTS};
use oxy_render::CameraView;

/// The view: 800 × 600 points, a hundred points a metre, the plane's origin in the middle.
const VIEW: Rect = Rect::from_min_max(Pos2::new(0., 0.), Pos2::new(800., 600.));
const GRID: f32 = 0.25;

fn screen(at: Vec2) -> Pos2 {
    Pos2::new(400. + at.x * 100., 300. - at.y * 100.)
}
fn plane(p: Pos2) -> Option<Vec2> {
    Some(Vec2::new((p.x - 400.) / 100., (300. - p.y) / 100.))
}

fn near(a: Vec2, b: Vec2) -> bool {
    (a - b).length() < 1e-4
}

fn tool(kind: Kind, mirror: bool) -> CurveTool {
    let mut tool = CurveTool::new(Some(Frame::new(
        CameraView::Front,
        Vec3::ZERO,
        Origin::Camera,
    )));
    let mut settings = *tool.settings();
    settings.kind = kind;
    settings.mirror = mirror;
    tool.set_settings(settings, None);
    tool
}

/// The drawing as the view above shows it, its result built.
fn shown(tool: &mut CurveTool) -> Shown {
    tool.refresh(Some(Mat4::IDENTITY));
    let origin = tool.line_origin();
    let outcome = tool.outcome().unwrap();
    let line = tool.line_shown().then(|| {
        let along = match tool.settings().line {
            Line::Vertical => Vec2::Y,
            Line::Horizontal => Vec2::X,
        };
        [screen(origin), screen(origin + along)]
    });
    Shown {
        points: tool
            .drawing
            .points
            .iter()
            .map(|p| Some(screen(p.at)))
            .collect(),
        outline: outcome
            .outline
            .iter()
            .map(|c| Some(screen(*c + origin)))
            .collect(),
        outline_closed: outcome.outline_closed,
        line,
        tab: line.and_then(|line| tab(line, VIEW, tool.settings().line)),
    }
}

/// What the person does in one frame.
#[derive(Clone, Copy, Default)]
struct Act {
    pressed: Option<Pos2>,
    down: bool,
    at: Option<Pos2>,
    alt: bool,
    shift: bool,
    double: bool,
}

fn frame(tool: &mut CurveTool, pointer: &mut Pointer, f: Act) -> Option<Said> {
    let shown = shown(tool);
    let input = Input {
        pressed: f.pressed,
        down: f.down,
        latest: f.at.or(f.pressed),
        hover: f.at.or(f.pressed),
        alt: f.alt,
        shift: f.shift,
        double: f.double,
        grid: GRID,
        plane: &plane,
    };
    step(tool, pointer, &shown, &input)
}

/// A whole click at `p`, pressed and let go in the same frame.
fn click_with(
    tool: &mut CurveTool,
    pointer: &mut Pointer,
    p: Pos2,
    modifiers: (bool, bool),
    double: bool,
) -> Option<Said> {
    frame(
        tool,
        pointer,
        Act {
            pressed: Some(p),
            down: false,
            at: Some(p),
            alt: modifiers.0,
            shift: modifiers.1,
            double,
        },
    )
}
fn click(tool: &mut CurveTool, pointer: &mut Pointer, at: Vec2) -> Option<Said> {
    click_with(tool, pointer, screen(at), (false, false), false)
}

/// A press at `from`, held to `to` and let go there.
fn drag(tool: &mut CurveTool, pointer: &mut Pointer, from: Pos2, to: Pos2, alt: bool) {
    frame(
        tool,
        pointer,
        Act {
            pressed: Some(from),
            down: true,
            at: Some(from),
            alt,
            ..Default::default()
        },
    );
    hold(tool, pointer, to, alt);
    frame(
        tool,
        pointer,
        Act {
            at: Some(to),
            alt,
            ..Default::default()
        },
    );
}
fn hold(tool: &mut CurveTool, pointer: &mut Pointer, to: Pos2, alt: bool) {
    frame(
        tool,
        pointer,
        Act {
            down: true,
            at: Some(to),
            alt,
            ..Default::default()
        },
    );
}

const SQUARE: [[f32; 2]; 4] = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];

fn square(pointer: &mut Pointer) -> CurveTool {
    let mut tool = tool(Kind::Plate, false);
    for [x, y] in SQUARE {
        assert_eq!(click(&mut tool, pointer, Vec2::new(x, y)), None);
    }
    tool
}

#[test]
fn while_the_curve_is_open_a_click_always_adds_at_its_end() {
    let mut pointer = Pointer::default();
    let mut tool = square(&mut pointer);
    assert_eq!(tool.drawing.points.len(), 4);
    // Right on the line between the second and the third point, without Shift: one more at
    // the end, never one in the middle.
    click(&mut tool, &mut pointer, Vec2::new(1., 0.));
    assert_eq!(tool.drawing.points.len(), 5);
    assert!(near(tool.drawing.points[4].at, Vec2::new(1., 0.)));
    assert!(!tool.finished());
    // A drag over the plane is no click.
    drag(
        &mut tool,
        &mut pointer,
        screen(Vec2::new(-2., 2.)),
        screen(Vec2::new(-2.5, 2.)),
        false,
    );
    assert_eq!(tool.drawing.points.len(), 5);
}

#[test]
fn a_click_on_the_first_point_closes_and_then_the_clicks_only_choose() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Plate, false);
    for [x, y] in &SQUARE[..2] {
        click(&mut tool, &mut pointer, Vec2::new(*x, *y));
    }
    // Two points: the first one is only chosen.
    let near_first = screen(Vec2::new(-1., -1.)) + egui::vec2(5., 0.);
    click_with(&mut tool, &mut pointer, near_first, (false, false), false);
    assert!(!tool.drawing.closed);
    assert_eq!(tool.drawing.selected, Some(0));
    assert_eq!(tool.drawing.points.len(), 2);
    click(&mut tool, &mut pointer, Vec2::new(1., 1.));
    let shown_now = shown(&mut tool);
    assert_eq!(target(&shown_now, near_first, false), Target::Point(0));
    click_with(&mut tool, &mut pointer, near_first, (false, false), false);
    assert!(
        tool.drawing.closed,
        "a click within reach of the first point closes"
    );
    assert_eq!(tool.drawing.points.len(), 3);
    // Closed, a click away from the points adds nothing and says how to go on.
    let said = click(&mut tool, &mut pointer, Vec2::new(-2., 2.));
    assert_eq!(said, Some(Said::Inform(FINISHED)));
    assert_eq!(tool.drawing.points.len(), 3);
    // The double click of the closing click does nothing more.
    click_with(&mut tool, &mut pointer, near_first, (false, false), true);
    assert_eq!(tool.drawing.points.len(), 3);
    assert_eq!(tool.drawing.selected, Some(0));
}

#[test]
fn a_mirrored_half_puts_its_first_point_on_the_line_and_never_closes_on_it() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Plate, true);
    click(&mut tool, &mut pointer, Vec2::new(0.6, 1.));
    assert!(
        near(tool.drawing.points[0].at, Vec2::new(0., 1.)),
        "onto the line"
    );
    click(&mut tool, &mut pointer, Vec2::new(1., 0.5));
    click(&mut tool, &mut pointer, Vec2::new(1., -0.5));
    // The first point is chosen, not closed: a half closes on the middle line.
    click(&mut tool, &mut pointer, Vec2::new(0., 1.));
    assert!(!tool.drawing.closed);
    assert_eq!(tool.drawing.selected, Some(0));
    // A double click on the last point says how a half ends.
    let last = screen(Vec2::new(1., -0.5));
    click_with(&mut tool, &mut pointer, last, (false, false), false);
    let said = click_with(&mut tool, &mut pointer, last, (false, false), true);
    assert_eq!(said, Some(Said::Inform(END_ON_LINE)));
    // A click 5 points from the middle line lands on it and ends the half.
    let near_line = screen(Vec2::new(0., -1.)) + egui::vec2(5., 0.);
    click_with(&mut tool, &mut pointer, near_line, (false, false), false);
    assert!(near(tool.drawing.points[3].at, Vec2::new(0., -1.)));
    assert!(tool.drawing.closed, "the half ends on the line");
}

#[test]
fn a_double_click_on_the_last_point_ends_and_egui_timing_alone_does_not() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Lathe, false);
    click(&mut tool, &mut pointer, Vec2::new(0.5, -1.));
    // egui counts two quick clicks anywhere as a double click: at another place it is a point.
    let b = screen(Vec2::new(0.8, 0.));
    click_with(&mut tool, &mut pointer, b, (false, false), true);
    assert_eq!(tool.drawing.points.len(), 2);
    assert!(!tool.finished());
    // The second click of a double click on the point just put ends the profile.
    click_with(
        &mut tool,
        &mut pointer,
        b + egui::vec2(1., 1.),
        (false, false),
        true,
    );
    assert!(tool.drawing.ended);
    assert_eq!(tool.drawing.points.len(), 2);
    assert_eq!(tool.undo(), Undone::Step, "ending is one step");
    assert!(!tool.drawing.ended);
    // A double click on a point that is not the last only chooses it.
    let mut pointer = Pointer::default();
    let a = screen(Vec2::new(0.5, -1.));
    click_with(&mut tool, &mut pointer, a, (false, false), false);
    click_with(&mut tool, &mut pointer, a, (false, false), true);
    assert!(!tool.drawing.ended);
    assert_eq!(tool.drawing.selected, Some(0));
}

#[test]
fn a_double_click_closes_a_placa_once_it_has_three_points() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Plate, false);
    click(&mut tool, &mut pointer, Vec2::new(-1., -1.));
    let b = screen(Vec2::new(1., -1.));
    click_with(&mut tool, &mut pointer, b, (false, false), false);
    let said = click_with(&mut tool, &mut pointer, b, (false, false), true);
    assert_eq!(said, Some(Said::Inform(END_FEW_PLATE)));
    let c = screen(Vec2::new(0., 1.));
    click_with(&mut tool, &mut pointer, c, (false, false), false);
    click_with(&mut tool, &mut pointer, c, (false, false), true);
    assert!(tool.drawing.closed);
    assert_eq!(tool.drawing.points.len(), 3);
}

#[test]
fn shift_click_on_the_line_puts_a_point_in_the_span_under_it() {
    let mut pointer = Pointer::default();
    let mut tool = square(&mut pointer);
    tool.close();
    let mut settings = *tool.settings();
    settings.segments = 1;
    tool.set_settings(settings, None);
    // The middle of the right side, between the second and the third point.
    let p = screen(Vec2::new(1., 0.2)) + egui::vec2(3., 0.);
    let shown_now = shown(&mut tool);
    assert_eq!(target(&shown_now, p, false), Target::Plane);
    let Target::Insert { segment, at, .. } = target(&shown_now, p, true) else {
        panic!("Shift over the line is an insertion");
    };
    assert_eq!(segment, 1);
    assert!(
        (at - screen(Vec2::new(1., 0.2))).length() < 1e-3,
        "the + is on the line"
    );
    click_with(&mut tool, &mut pointer, p, (false, true), false);
    assert_eq!(tool.drawing.points.len(), 5);
    assert!((tool.drawing.points[2].at - Vec2::new(1., 0.2)).length() < 1e-4);
    assert_eq!(tool.drawing.selected, Some(2));
    assert!(tool.drawing.closed);
    // Away from the line Shift+click is a plain click: on a closed outline, nothing.
    let said = click_with(
        &mut tool,
        &mut pointer,
        screen(Vec2::new(3., 0.)),
        (false, true),
        false,
    );
    assert_eq!(said, Some(Said::Inform(FINISHED)));
    assert_eq!(tool.drawing.points.len(), 5);
}

#[test]
fn shift_click_on_the_mirrored_side_puts_the_point_in_the_drawn_half() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Plate, true);
    let mut settings = *tool.settings();
    settings.segments = 1;
    tool.set_settings(settings, None);
    for [x, y] in [[0., 1.], [1., 1.], [1., -1.], [0., -1.]] {
        click(&mut tool, &mut pointer, Vec2::new(x, y));
    }
    assert!(tool.drawing.closed);
    // On the left side, which the mirror makes of the right one.
    let p = screen(Vec2::new(-1., 0.3));
    let shown_now = shown(&mut tool);
    let Target::Insert { segment, t, .. } = target(&shown_now, p, true) else {
        panic!("the mirrored side takes Shift+click too");
    };
    assert_eq!(
        insert_at(&tool, segment, t).map(|(after, _)| after),
        Some(1)
    );
    click_with(&mut tool, &mut pointer, p, (false, true), false);
    assert_eq!(tool.drawing.points.len(), 5);
    assert!((tool.drawing.points[2].at - Vec2::new(1., 0.3)).length() < 1e-4);
}

#[test]
fn a_point_dragged_moves_as_one_step_and_esc_puts_it_back() {
    let mut pointer = Pointer::default();
    let mut tool = square(&mut pointer);
    let from = screen(Vec2::new(1., 1.));
    let to = screen(Vec2::new(1.5, 1.2));
    // Esc (or Ctrl+Z, or the loss of focus) in the middle of the drag.
    frame(
        &mut tool,
        &mut pointer,
        Act {
            pressed: Some(from),
            down: true,
            at: Some(from),
            ..Default::default()
        },
    );
    hold(&mut tool, &mut pointer, to, false);
    assert_eq!(pointer.press, Some(Press::Dragging));
    assert!(near(tool.drawing.points[2].at, Vec2::new(1.5, 1.2)));
    assert!(cancel_press(&mut tool, &mut pointer));
    assert!(near(tool.drawing.points[2].at, Vec2::new(1., 1.)));
    assert!(pointer.press.is_none());
    // Letting go after that does nothing more.
    frame(
        &mut tool,
        &mut pointer,
        Act {
            at: Some(to),
            ..Default::default()
        },
    );
    assert_eq!(tool.drawing.points.len(), 4);
    assert!(near(tool.drawing.points[2].at, Vec2::new(1., 1.)));
    // A whole drag is one step of the undo, which takes it back alone.
    drag(&mut tool, &mut pointer, from, to, false);
    assert!(near(tool.drawing.points[2].at, Vec2::new(1.5, 1.2)));
    assert_eq!(tool.drawing.points.len(), 4, "a drag adds no point");
    assert_eq!(tool.undo(), Undone::Step);
    assert!(near(tool.drawing.points[2].at, Vec2::new(1., 1.)));
    assert_eq!(tool.drawing.points.len(), 4);
    // Under the threshold the press is a click: the point is chosen.
    drag(
        &mut tool,
        &mut pointer,
        from,
        from + egui::vec2(2., 1.),
        false,
    );
    assert!(near(tool.drawing.points[2].at, Vec2::new(1., 1.)));
    assert_eq!(tool.drawing.selected, Some(2));
}

#[test]
fn nothing_held_lets_esc_and_ctrl_z_go_on_to_the_tool() {
    let mut pointer = Pointer::default();
    let mut tool = square(&mut pointer);
    assert!(!cancel_press(&mut tool, &mut pointer));
    // A press not yet moved is still a click when it is let go.
    let p = screen(Vec2::new(1., 1.));
    frame(
        &mut tool,
        &mut pointer,
        Act {
            pressed: Some(p),
            down: true,
            at: Some(p),
            ..Default::default()
        },
    );
    assert!(!cancel_press(&mut tool, &mut pointer));
    assert!(matches!(pointer.press, Some(Press::Point { index: 2, .. })));
}

#[test]
fn the_line_moves_by_its_tab_only_and_esc_puts_it_back() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Lathe, false);
    let shown_now = shown(&mut tool);
    let tab = shown_now
        .tab
        .expect("the axis has its tab at the top of the view");
    assert!((tab.center().x - 400.).abs() < 1e-3);
    assert!(tab.top() >= VIEW.top());
    // A click on the axis itself is a point, not a move of the axis.
    let on_axis = screen(Vec2::new(0., -1.));
    drag(
        &mut tool,
        &mut pointer,
        on_axis,
        on_axis + egui::vec2(40., 0.),
        false,
    );
    assert_eq!(tool.settings().axis_offset, 0.);
    click(&mut tool, &mut pointer, Vec2::new(0.02, -1.));
    assert_eq!(tool.drawing.points.len(), 1);
    assert!(
        near(tool.drawing.points[0].at, Vec2::new(0., -1.)),
        "on the axis"
    );
    let before = tool.drawing.clone();
    // By the tab, it follows the pointer across: 30 points right are 0,3 m.
    let grab = tab.center();
    frame(
        &mut tool,
        &mut pointer,
        Act {
            pressed: Some(grab),
            down: true,
            at: Some(grab),
            ..Default::default()
        },
    );
    hold(&mut tool, &mut pointer, grab + egui::vec2(20., 0.), false);
    hold(&mut tool, &mut pointer, grab + egui::vec2(30., 7.), false);
    assert!((tool.settings().axis_offset - 0.3).abs() < 1e-4);
    assert!(
        near(tool.drawing.points[0].at, Vec2::new(0., -1.)),
        "a Torno profile stays where it was drawn"
    );
    assert!(cancel_press(&mut tool, &mut pointer));
    assert_eq!(
        tool.drawing, before,
        "Esc puts the axis back, the drawing as it was"
    );
    // A whole move is one step.
    drag(
        &mut tool,
        &mut pointer,
        grab,
        grab + egui::vec2(-50., 0.),
        false,
    );
    assert!((tool.settings().axis_offset + 0.5).abs() < 1e-4);
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.settings().axis_offset, 0.);
    assert_eq!(tool.drawing.points.len(), 1, "only the move went back");
}

#[test]
fn the_line_snaps_to_the_grid_only_when_the_card_says_so_and_never_with_alt() {
    let mut tool = tool(Kind::Lathe, false);
    let drag = LineDrag {
        offset: 0.,
        start: Vec2::ZERO,
        moved: false,
    };
    let now = Vec2::new(0.37, 4.);
    assert!((line_offset(&tool, drag, now, false, GRID) - 0.37).abs() < 1e-6);
    let mut settings = *tool.settings();
    settings.snap_grid = true;
    tool.set_settings(settings, None);
    assert!((line_offset(&tool, drag, now, false, GRID) - 0.25).abs() < 1e-6);
    assert!((line_offset(&tool, drag, now, true, GRID) - 0.37).abs() < 1e-6);
    // Within its reach, however far the pointer goes.
    assert_eq!(
        line_offset(&tool, drag, Vec2::new(5000., 0.), true, GRID),
        LINE_REACH
    );
    // A horizontal axis follows the pointer up and down.
    settings.line = Line::Horizontal;
    settings.snap_grid = false;
    tool.set_settings(settings, None);
    assert!((line_offset(&tool, drag, now, false, GRID) - 4.).abs() < 1e-6);
}

#[test]
fn points_land_on_the_line_and_the_grid_unless_alt_is_held() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Lathe, false);
    let near_axis = screen(Vec2::new(0., 0.5)) + egui::vec2(6., 0.);
    click_with(&mut tool, &mut pointer, near_axis, (false, false), false);
    assert_eq!(
        tool.drawing.points[0].at.x, 0.,
        "within 8 points: on the axis"
    );
    click_with(
        &mut tool,
        &mut pointer,
        near_axis + egui::vec2(0., 30.),
        (true, false),
        false,
    );
    assert!(
        (tool.drawing.points[1].at.x - 0.06).abs() < 1e-4,
        "Alt: where it was clicked"
    );
    // The grid only once the card turns it on, and never with Alt.
    let p = Vec2::new(0.62, 0.9);
    click(&mut tool, &mut pointer, p);
    assert!((tool.drawing.points[2].at - p).length() < 1e-4);
    let mut settings = *tool.settings();
    settings.snap_grid = true;
    tool.set_settings(settings, None);
    click(&mut tool, &mut pointer, Vec2::new(0.62, 1.4));
    assert!((tool.drawing.points[3].at - Vec2::new(0.5, 1.5)).length() < 1e-4);
    click_with(
        &mut tool,
        &mut pointer,
        screen(Vec2::new(0.62, 1.9)),
        (true, false),
        false,
    );
    assert!((tool.drawing.points[4].at - Vec2::new(0.62, 1.9)).length() < 1e-4);
}

#[test]
fn the_nearest_point_wins_and_the_tab_comes_first() {
    let mut tool = tool(Kind::Lathe, false);
    tool.add_point(Vec2::new(0.5, 0.)).unwrap();
    tool.add_point(Vec2::new(0.6, 0.)).unwrap();
    let shown_now = shown(&mut tool);
    // 4 points from the first and 6 from the second, both within reach.
    assert_eq!(
        target(&shown_now, screen(Vec2::new(0.54, 0.)), false),
        Target::Point(0)
    );
    assert_eq!(
        target(&shown_now, screen(Vec2::new(0.56, 0.)), false),
        Target::Point(1)
    );
    assert_eq!(
        target(&shown_now, screen(Vec2::new(0.5, 0.2)), false),
        Target::Plane
    );
    assert_eq!(
        target(&shown_now, shown_now.tab.unwrap().center(), false),
        Target::Tab
    );
}

#[test]
fn the_256th_click_says_the_curve_is_full() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Lathe, false);
    for i in 0..MAX_POINTS {
        tool.add_point(Vec2::new(0.5 + i as f32 * 0.001, i as f32 * 0.01))
            .unwrap();
    }
    let said = click(&mut tool, &mut pointer, Vec2::new(-3., -2.5));
    assert_eq!(said, Some(Said::Warn(TOO_MANY_POINTS.into())));
    assert_eq!(tool.drawing.points.len(), MAX_POINTS);
}

#[test]
fn a_click_chooses_the_point_v_turns_into_a_corner() {
    let mut pointer = Pointer::default();
    let mut tool = square(&mut pointer);
    click(&mut tool, &mut pointer, Vec2::new(1., -1.));
    assert_eq!(tool.drawing.selected, Some(1));
    assert_eq!(tool.drawing.points.len(), 4, "a click on a point adds none");
    // What V does.
    assert!(tool.toggle_selected_corner());
    assert!(tool.drawing.points[1].corner);
    assert!(tool.toggle_selected_corner());
    assert!(!tool.drawing.points[1].corner);
}

#[test]
fn the_line_is_drawn_across_the_view_and_its_tab_stays_in_it() {
    let vertical = [Pos2::new(250., 300.), Pos2::new(250., 200.)];
    assert_eq!(
        across_rect(vertical, VIEW),
        Some([Pos2::new(250., 600.), Pos2::new(250., 0.)])
    );
    let tab_rect = tab(vertical, VIEW, Line::Vertical).unwrap();
    assert!((tab_rect.center().x - 250.).abs() < 1e-3);
    assert!(VIEW.contains_rect(tab_rect));
    let horizontal = [Pos2::new(100., 420.), Pos2::new(200., 420.)];
    let tab_rect = tab(horizontal, VIEW, Line::Horizontal).unwrap();
    assert!((tab_rect.center().y - 420.).abs() < 1e-3);
    assert!(VIEW.contains_rect(tab_rect));
    // Out of the view, no tab: the card's Posição moves it then.
    let away = [Pos2::new(900., 300.), Pos2::new(900., 200.)];
    assert_eq!(tab(away, VIEW, Line::Vertical), None);
    assert_eq!(across_rect(away, VIEW), None);
}

#[test]
fn shift_click_puts_a_point_into_a_half_not_ended_on_the_line_yet() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Plate, true);
    for [x, y] in [[0., 1.], [0.8, 0.8], [1.2, 0.], [0.8, -0.8]] {
        click(&mut tool, &mut pointer, Vec2::new(x, y));
    }
    assert!(!tool.finished(), "the last point is off the line");
    // The smooth line so far: three spans of three segments, the drawn side only.
    let outline = tool.refresh(Some(Mat4::IDENTITY)).outline.clone();
    assert_eq!(outline.len(), 3 * 3 + 1);
    let middle = (outline[4] + outline[5]) * 0.5 + tool.line_origin();
    click_with(
        &mut tool,
        &mut pointer,
        screen(middle),
        (false, true),
        false,
    );
    assert_eq!(tool.drawing.points.len(), 5);
    assert_eq!(
        tool.drawing.selected,
        Some(2),
        "after the second clicked point"
    );
    assert!(near(tool.drawing.points[2].at, middle));
}

#[test]
fn a_double_click_where_a_snapped_point_went_ends_and_never_stacks_one() {
    let mut pointer = Pointer::default();
    let mut tool = tool(Kind::Plate, false);
    let mut settings = *tool.settings();
    settings.snap_grid = true;
    tool.set_settings(settings, None);
    for [x, y] in [[-1., -1.], [1., -1.]] {
        click(&mut tool, &mut pointer, Vec2::new(x, y));
    }
    // 14 points from the grid node the point lands on: farther than a point's reach.
    let off = screen(Vec2::new(1.1, 1.1));
    click_with(&mut tool, &mut pointer, off, (false, false), false);
    assert_eq!(tool.drawing.points.len(), 3);
    assert!(near(tool.drawing.points[2].at, Vec2::new(1., 1.)));
    // The same place again, slowly: nothing.
    click_with(&mut tool, &mut pointer, off, (false, false), false);
    assert_eq!(tool.drawing.points.len(), 3);
    assert!(!tool.drawing.closed);
    // And as the second click of a double click: the outline ends, closed.
    click_with(&mut tool, &mut pointer, off, (false, false), true);
    assert_eq!(tool.drawing.points.len(), 3);
    assert!(tool.drawing.closed);
}

#[test]
fn keys_that_edit_during_a_drag_leave_its_step_whole() {
    let mut pointer = Pointer::default();
    let mut tool = square(&mut pointer);
    let before = tool.drawing.clone();
    let from = screen(Vec2::new(1., -1.));
    frame(
        &mut tool,
        &mut pointer,
        Act {
            pressed: Some(from),
            down: true,
            at: Some(from),
            ..Default::default()
        },
    );
    hold(&mut tool, &mut pointer, screen(Vec2::new(2., -1.)), false);
    // V and Backspace while the point is held change nothing.
    assert!(!tool.toggle_corner(1));
    assert!(!tool.remove_selected_or_last());
    hold(&mut tool, &mut pointer, screen(Vec2::new(3., -1.)), false);
    // Esc: the point is back, and the undo is as it was before the drag.
    assert!(cancel_press(&mut tool, &mut pointer));
    assert_eq!(tool.drawing.points, before.points);
    assert_eq!(tool.undo(), Undone::Step);
    assert_eq!(tool.drawing.points.len(), 3);
}
