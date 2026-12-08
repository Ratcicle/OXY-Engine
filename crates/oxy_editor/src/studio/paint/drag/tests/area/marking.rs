//! Selecionar área in the whole editor: the rectangle the pointer draws, what gives it up, the
//! ants, and what Esc, Delete, Apagar and Ctrl+A do with an area marked.
use super::*;
use crate::studio::paint::{RING, ants, area::ERASE_STEP, options};

/// Every tool of the Pintura tab.
const ALL: [PaintTool; 9] = [
    PaintTool::Brush,
    PaintTool::Eraser,
    PaintTool::Stamp,
    PaintTool::Fill,
    PaintTool::Gradient,
    PaintTool::Shapes,
    PaintTool::Sample,
    PaintTool::Select,
    PaintTool::Area,
];

impl Bench {
    /// Selecionar área, with the area of most tests marked.
    fn marking() -> Self {
        let mut bench = Self::tool(PaintTool::Area);
        bench.mark(area());
        bench
    }
    fn erased(&self, area: PixelBox) -> PaintImage {
        let mut image = self.start.clone();
        let mask = area.mask(SIZE).unwrap();
        image.fill_mask(&mask, [0; 4]).unwrap();
        image
    }
    fn piece_lives(&self, what: &str) {
        assert!(self.h.editor.scene().entity("Caixa").is_some(), "{what}");
        assert_eq!(self.h.editor.selected.as_deref(), Some("Caixa"), "{what}");
    }
    fn piece_is_gone(&self, what: &str) {
        assert!(self.h.editor.scene().entity("Caixa").is_none(), "{what}");
    }
    /// A click on the empty part of the Library, which gives it the keys.
    pub(super) fn click_library(&mut self) {
        self.h.editor.set_dock_open(true);
        self.rest(20);
        let panel = self.h.control("Painel da Biblioteca").unwrap();
        self.click_at(panel.max - vec2(30., 12.));
        assert!(self.h.editor.library_focused());
    }
    /// The dashes of the ants in the last frame: short white lines, over the texture.
    pub(super) fn dashes(&self) -> Vec<[Pos2; 2]> {
        fn find(shape: &egui::Shape, found: &mut Vec<[Pos2; 2]>) {
            match shape {
                egui::Shape::LineSegment { points, stroke } if *stroke == RING => {
                    found.push(*points);
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| find(shape, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &self.h.shapes {
            find(&clipped.shape, &mut found);
        }
        found
    }
}

#[test]
fn the_rectangle_is_the_pixels_under_the_pointer_at_any_zoom() {
    let mut single = false;
    for steps in [0, 3, 6, 40] {
        let mut bench = Bench::tool(PaintTool::Area);
        let panel = bench.h.control(panel::CANVAS).unwrap();
        let middle = bench.rect().intersect(panel).center();
        for _ in 0..steps {
            let view = &mut bench.h.editor.studio.view;
            view.zoom_about(panel, SIZE, middle, 1.25);
        }
        bench.rest(1);
        let (rect, size) = (bench.rect(), bench.rect().size());
        let shown = rect.intersect(panel);
        let pixel = |at: Pos2| {
            [
                ((at.x - rect.left()) / size.x * SIZE[0] as f32) as u32,
                ((at.y - rect.top()) / size.y * SIZE[1] as f32) as u32,
            ]
        };
        let at = |x: f32, y: f32| shown.lerp_inside(vec2(x, y));
        for (from, to) in [
            (at(0.31, 0.33), at(0.72, 0.64)),
            (at(0.72, 0.64), at(0.31, 0.33)),
            (at(0.31, 0.64), at(0.72, 0.33)),
            (at(0.72, 0.33), at(0.31, 0.64)),
            // Seven points: a drag, and at the largest zoom all of it in one pixel.
            (middle, middle + vec2(7., 0.)),
        ] {
            let expected = PixelBox::new(pixel(from), pixel(to));
            // From inside the area it would move the pixels.
            bench.h.editor.drop_paint_area();
            bench.press_at(from);
            bench.move_at(from.lerp(to, 0.5));
            bench.move_at(to);
            bench.release_at(to);
            assert_eq!(bench.marked(), Some(expected), "{steps}: {from} to {to}");
            single |= expected.width() == 1 && expected.height() == 1;
        }
        bench.untouched("marking");
    }
    assert!(single, "a drag inside one pixel marks it");
}

#[test]
fn the_rectangle_stops_at_the_edges_of_the_image() {
    let mut bench = Bench::tool(PaintTool::Area);
    let window = vec2(WINDOW.x, WINDOW.y);
    for (to, expected) in [
        (pos2(1., 1.), [[0, 0], [20, 20]]),
        (pos2(window.x - 2., window.y - 2.), [[20, 20], [63, 47]]),
        (pos2(window.x - 2., 1.), [[20, 0], [63, 20]]),
    ] {
        let from = bench.at([20, 20]);
        bench.h.editor.drop_paint_area();
        bench.press_at(from);
        bench.move_at(to);
        let expected = PixelBox::new(expected[0], expected[1]);
        assert_eq!(bench.h.editor.shown_paint_area(), Some(expected));
        bench.release_at(to);
        assert_eq!(bench.marked(), Some(expected), "{to}");
    }
    bench.untouched("marking");
}

#[test]
fn shift_marks_a_square_in_the_four_directions() {
    for (to, square) in [
        ([40, 25], [[20, 20], [40, 40]]),
        ([4, 25], [[4, 20], [20, 36]]),
        ([4, 15], [[4, 4], [20, 20]]),
        ([25, 4], [[20, 4], [36, 20]]),
    ] {
        let mut bench = Bench::tool(PaintTool::Area);
        bench.h.modifiers = Modifiers::SHIFT;
        bench.drag([20, 20], to);
        let square = PixelBox::new(square[0], square[1]);
        assert_eq!(bench.marked(), Some(square), "{to:?}");
        bench.untouched("a square");
    }
}

#[test]
fn row_03_a_click_outside_lets_go_of_the_area_and_one_inside_keeps_it() {
    let mut bench = Bench::marking();
    let (inside, outside) = (bench.at([20, 20]), bench.at([50, 40]));
    bench.click_at(inside);
    bench.stays("a click inside");
    // A hand that shakes a little still clicks.
    bench.press_at(inside);
    bench.move_at(inside + vec2(3., 2.));
    bench.release_at(inside + vec2(3., 2.));
    bench.stays("a click that moved");
    bench.click_at(outside);
    bench.goes("a click outside");
    bench.click_at(outside);
    bench.goes("a click with no area");
    // The press and the release in one frame.
    bench.mark(area());
    let both = vec![
        bench.h.button(outside, true),
        bench.h.button(outside, false),
    ];
    bench.h.frame(both);
    bench.goes("a click of one frame");
    // With the whole image marked, beside it is the only outside.
    bench.mark(PixelBox::image(SIZE));
    let panel = bench.h.control(panel::CANVAS).unwrap();
    bench.h.editor.studio.view.step(panel, SIZE, false);
    bench.rest(1);
    let beside = pos2(bench.rect().left() - 10., bench.rect().center().y);
    assert!(panel.contains(beside));
    bench.click_at(beside);
    bench.goes("a click beside the image");
    // A drag from there marks what it reaches of the image, and one that reaches none, nothing.
    let to = bench.at([9, 30]);
    bench.press_at(beside);
    bench.move_at(to);
    bench.release_at(to);
    let reached = bench.marked().unwrap();
    assert_eq!((reached.min()[0], reached.max()), (0, [9, 30]));
    bench.press_at(beside);
    bench.move_at(beside - vec2(0., 12.));
    bench.release_at(beside - vec2(0., 12.));
    assert_eq!(bench.marked(), Some(reached), "it touched no pixel");
    bench.untouched("clicks");
}

#[test]
fn the_area_of_before_stays_until_the_button_goes_up() {
    let mut bench = Bench::marking();
    bench.hold([10, 20], [30, 29]);
    let drawn = PixelBox::new([10, 20], [30, 29]);
    assert_eq!(bench.marked(), Some(area()));
    assert_eq!(bench.h.editor.shown_paint_area(), Some(drawn));
    let to = bench.at([30, 29]);
    bench.release_at(to);
    assert_eq!(bench.marked(), Some(drawn));
    bench.untouched("another area");
}

#[test]
fn what_gives_the_drag_up_keeps_the_area_of_before_and_undoes_nothing() {
    type GiveUp = fn(&mut Bench);
    let ways: [(&str, GiveUp); 6] = [
        ("Esc", |b| b.h.key(Key::Escape, Modifiers::NONE)),
        ("Ctrl+Z", |b| b.command(Key::Z)),
        ("Ctrl+Y", |b| b.command(Key::Y)),
        ("the focus", |b| {
            b.h.focused = false;
            b.h.frame(vec![Event::WindowFocused(false)]);
            b.h.focused = true;
            b.h.frame(vec![Event::WindowFocused(true)]);
        }),
        ("the focus, in one frame", |b| {
            b.h.frame(vec![
                Event::WindowFocused(false),
                Event::WindowFocused(true),
            ]);
        }),
        ("a release nobody saw", |b| {
            let at = b.at([50, 40]);
            b.h.frame(vec![b.h.button(at, true)]);
        }),
    ];
    for before in [None, Some(area())] {
        for (what, give_up) in ways {
            // A step to undo and one to redo.
            let mut bench = Bench::tool(PaintTool::Shapes);
            bench.drag([1, 1], [3, 3]);
            let one = bench.image().clone();
            bench.drag([5, 1], [8, 3]);
            bench.command(Key::Z);
            bench.h.editor.studio.tool = PaintTool::Area;
            if let Some(area) = before {
                bench.mark(area);
            }
            bench.hold([50, 20], [30, 40]);
            assert!(bench.dragging(), "{what}");
            give_up(&mut bench);
            if what != "a release nobody saw" {
                assert!(!bench.dragging(), "{what}");
                // The button still held marks nothing, nor lets go when it goes up.
                let at = bench.at([60, 45]);
                bench.move_at(at);
                assert!(!bench.dragging(), "{what}");
                assert_eq!(bench.h.editor.shown_paint_area(), before, "{what}");
                bench.release_at(at);
                assert_eq!(bench.marked(), before, "{what}");
            } else {
                // That press is a drag of its own.
                assert_eq!(bench.marked(), before, "{what}");
                assert_eq!(bench.h.editor.shown_paint_area(), before, "{what}");
                bench.h.key(Key::Escape, Modifiers::NONE);
                let at = bench.at([50, 40]);
                bench.release_at(at);
                assert_eq!(bench.marked(), before, "{what}");
            }
            assert_image!(bench.image(), &one, "{what}");
            assert_eq!(bench.h.steps(), (1, false), "{what}");
            // The next drag marks.
            bench.drag([2, 2], [9, 9]);
            let next = PixelBox::new([2, 2], [9, 9]);
            assert_eq!(bench.marked(), Some(next), "{what}");
        }
    }
}

#[test]
fn escape_held_after_a_drag_it_gave_up_keeps_the_area() {
    let mut bench = Bench::marking();
    bench.hold([2, 2], [50, 40]);
    let press = bench.h.key_event(Key::Escape, true);
    bench.h.frame(vec![press.clone()]);
    let at = bench.at([50, 40]);
    bench.release_at(at);
    for _ in 0..5 {
        bench.h.frame(vec![press.clone()]);
    }
    bench.stays("the same press");
    let up = bench.h.key_event(Key::Escape, false);
    bench.h.frame(vec![up]);
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.goes("the next press");
}

#[test]
fn a_save_in_the_middle_of_the_drag_lets_it_go_on() {
    for by_agent in [false, true] {
        let mut bench = Bench::marking();
        bench.hold([2, 2], [50, 40]);
        if by_agent {
            assert!(bench.h.editor.save_from("Agente: "));
        } else {
            bench.command(Key::S);
        }
        bench.rest(1);
        assert!(bench.dragging());
        assert_eq!(bench.marked(), Some(area()));
        let to = bench.at([51, 41]);
        bench.move_at(to);
        bench.release_at(to);
        let drawn = PixelBox::new([2, 2], [51, 41]);
        assert_eq!(bench.marked(), Some(drawn));
        bench.untouched("a save");
    }
}

#[test]
fn a_marked_area_leaves_nothing_to_save_and_the_agents_free() {
    let mut bench = Bench::tool(PaintTool::Area);
    bench.drag([12, 9], [41, 33]);
    assert_eq!(bench.marked(), Some(area()));
    bench.untouched("marked by hand");
    assert!(!bench.h.person_editing(), "a resting area holds no agent");
    bench.hold([1, 1], [8, 8]);
    assert!(bench.h.person_editing(), "a drag does");
    let at = bench.at([8, 8]);
    bench.release_at(at);
    assert!(!bench.h.person_editing());
    bench.h.close = true;
    bench.rest(1);
    assert!(bench.h.closes(), "nothing to save");
}

#[test]
fn alt_click_is_the_dropper_and_the_zoom_keeps_the_first_pixel() {
    let mut bench = Bench::marking();
    let at = bench.at([50, 40]);
    bench.h.modifiers = Modifiers::ALT;
    bench.click_at(at);
    bench.h.modifiers = Modifiers::NONE;
    assert_eq!(bench.h.editor.qa_brush_color(), bench.start.pixel(50, 40));
    bench.stays("Alt+click");
    bench.hold([10, 10], [20, 20]);
    let panel = bench.h.control(panel::CANVAS).unwrap();
    let view = &mut bench.h.editor.studio.view;
    view.zoom_about(panel, SIZE, panel.center(), 1.5);
    bench.rest(1);
    let to = bench.at([24, 21]);
    bench.move_at(to);
    bench.release_at(to);
    let drawn = PixelBox::new([10, 10], [24, 21]);
    assert_eq!(bench.marked(), Some(drawn));
}

#[test]
fn row_01_another_tool_by_key_or_by_button_keeps_the_area() {
    let mut bench = Bench::marking();
    for (key, tool) in [
        (Key::B, PaintTool::Brush),
        (Key::E, PaintTool::Eraser),
        (Key::S, PaintTool::Stamp),
        (Key::G, PaintTool::Fill),
        (Key::D, PaintTool::Gradient),
        (Key::U, PaintTool::Shapes),
        (Key::I, PaintTool::Sample),
        (Key::F, PaintTool::Select),
        (Key::M, PaintTool::Area),
    ] {
        bench.h.key(key, Modifiers::NONE);
        assert_eq!(bench.h.editor.studio.tool, tool);
        bench.stays("a key");
    }
    for (name, tool) in [
        ("Pincel", PaintTool::Brush),
        ("Selecionar área", PaintTool::Area),
    ] {
        bench.click(name);
        assert_eq!(bench.h.editor.studio.tool, tool);
        bench.stays(name);
    }
}

#[test]
fn row_05_escape_lets_go_of_the_area_with_every_tool() {
    for tool in ALL {
        let mut bench = Bench::marking();
        bench.h.editor.studio.tool = tool;
        bench.h.key(Key::Escape, Modifiers::NONE);
        bench.goes(&format!("{tool:?}"));
        bench.piece_lives("Esc");
        assert_eq!(bench.h.editor.studio.tool, tool);
        bench.untouched("Esc");
    }
}

#[test]
fn an_escape_for_something_else_keeps_the_area() {
    let escape = |bench: &mut Bench, what: &str| {
        bench.h.key(Key::Escape, Modifiers::NONE);
        bench.rest(20);
        bench.stays(what);
    };
    // An open menu.
    let mut bench = Bench::marking();
    bench.click("Textura");
    escape(&mut bench, "a menu");
    // A dialog.
    bench.h.editor.open_texture_size();
    bench.rest(3);
    escape(&mut bench, "a dialog");
    bench.h.editor.studio.resize = None;
    bench.rest(3);
    // A text field: egui takes the focus from it before the frame.
    bench.h.editor.begin_rename();
    bench.rest(3);
    assert!(bench.h.editor.was_typing);
    escape(&mut bench, "a text field");
    assert!(!bench.h.editor.was_typing);
    // A stroke, with the button down: the Esc is not of the area.
    bench.h.editor.studio.tool = PaintTool::Brush;
    bench.hold([15, 15], [20, 20]);
    escape(&mut bench, "a stroke");
    let at = bench.at([20, 20]);
    bench.release_at(at);
    // Another tab of the Studio, where the area does not show.
    bench.h.editor.studio.tab = StudioTab::Model;
    bench.rest(1);
    escape(&mut bench, "Modelagem");
    bench.h.editor.studio.tab = StudioTab::Paint;
    bench.rest(1);
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.goes("nothing else open");
}

#[test]
fn row_12_delete_erases_the_area_in_one_step_with_every_tool() {
    for tool in ALL {
        let mut bench = Bench::marking();
        bench.h.editor.studio.tool = tool;
        bench.rest(1);
        bench.h.key(Key::Delete, Modifiers::NONE);
        bench.piece_lives("Delete");
        let erased = bench.erased(area());
        assert_image!(bench.image(), &erased, "{tool:?}");
        assert_eq!(bench.h.steps(), (1, false), "{tool:?}");
        assert_eq!(bench.h.undo_label(), Some(ERASE_STEP));
        bench.stays("the area");
        // Every pixel is transparent already: no step, and still not the piece.
        bench.h.key(Key::Delete, Modifiers::NONE);
        bench.piece_lives("a second Delete");
        assert_eq!(bench.h.steps(), (1, false), "{tool:?}");
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start, "{tool:?}");
        bench.stays("the undo");
        bench.command(Key::Y);
        assert_image!(bench.image(), &erased, "{tool:?}");
    }
}

#[test]
fn delete_erases_the_whole_rectangle_whatever_faces_are_selected() {
    let mut bench = Bench::marking();
    let faces = bench.faces();
    bench.h.editor.select_mesh_faces(faces[..1].to_vec());
    bench.h.editor.studio.options.face_lock = true;
    bench.rest(1);
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.piece_lives("locked faces");
    assert_image!(bench.image(), &bench.erased(area()));
}

#[test]
fn the_button_erases_as_the_key_does_and_waits_for_an_area() {
    let mut bench = Bench::tool(PaintTool::Area);
    bench.click(options::ERASE);
    bench.untouched("no area");
    bench.mark(area());
    bench.click(options::ERASE);
    assert_image!(bench.image(), &bench.erased(area()));
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.h.undo_label(), Some(ERASE_STEP));
    bench.stays("Apagar");
    bench.piece_lives("Apagar");
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
    // No other tool has it.
    for tool in &ALL[..7] {
        bench.h.editor.studio.tool = *tool;
        bench.rest(2);
        assert!(!bench.h.shows(options::ERASE), "{tool:?}");
    }
}

#[test]
fn no_delete_over_an_area_reaches_the_piece() {
    // A button held, with a stroke, with the drag of the area, and of the first area.
    for (tool, before) in [
        (PaintTool::Brush, Some(area())),
        (PaintTool::Shapes, Some(area())),
        (PaintTool::Area, Some(area())),
        (PaintTool::Area, None),
    ] {
        let what = format!("{tool:?} {before:?}");
        let mut bench = Bench::tool(tool);
        if let Some(area) = before {
            bench.mark(area);
        }
        bench.hold([1, 40], [8, 45]);
        let press = bench.h.key_event(Key::Delete, true);
        bench.h.frame(vec![press.clone()]);
        bench.piece_lives(&what);
        let at = bench.at([8, 45]);
        bench.release_at(at);
        // The key still down repeats, with the button up.
        for _ in 0..5 {
            bench.h.frame(vec![press.clone()]);
        }
        bench.piece_lives(&what);
        bench.untouched(&what);
    }
    // The same press goes on after the area went: its repeats do not delete the piece.
    let mut bench = Bench::marking();
    let press = bench.h.key_event(Key::Delete, true);
    bench.h.frame(vec![press.clone()]);
    bench.h.editor.drop_paint_area();
    for _ in 0..5 {
        bench.h.frame(vec![press.clone()]);
    }
    bench.piece_lives("repeats");
    let up = bench.h.key_event(Key::Delete, false);
    bench.h.frame(vec![up]);
    bench.piece_lives("the release");
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.piece_is_gone("a press of its own, with no area");
    // A dialog over the Pintura tab.
    let mut bench = Bench::marking();
    bench.h.editor.open_texture_size();
    bench.rest(3);
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.piece_lives("a dialog");
    bench.untouched("a dialog");
}

#[test]
fn row_13_delete_is_of_the_piece_without_an_area_and_of_the_panel_last_clicked() {
    for tool in ALL {
        let mut bench = Bench::tool(tool);
        bench.h.key(Key::Delete, Modifiers::NONE);
        bench.piece_is_gone(&format!("{tool:?}, no area"));
    }
    // The Hierarchy.
    let mut bench = Bench::marking();
    bench.click("Objeto: Caixa");
    bench.stays("the piece clicked in the Hierarchy");
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.piece_is_gone("the last click was in the Hierarchy");
    // A click back on the texture gives the key to the area again.
    let mut bench = Bench::marking();
    bench.click("Objeto: Caixa");
    let at = bench.at([20, 20]);
    bench.click_at(at);
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.piece_lives("the texture clicked");
    assert_image!(bench.image(), &bench.erased(area()));
    // The Library, where nothing is selected: neither the piece nor the area.
    let mut bench = Bench::marking();
    bench.click_library();
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.piece_lives("the Library");
    bench.untouched("the Library");
    bench.stays("the Library");
    // In Modelagem the area does not show, and the key is the piece's.
    let mut bench = Bench::marking();
    bench.h.editor.studio.tab = StudioTab::Model;
    bench.rest(1);
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.piece_is_gone("Modelagem");
}

#[test]
fn row_18_ctrl_a_marks_the_whole_image_only_with_selecionar_area() {
    let whole = PixelBox::image(SIZE);
    let mut bench = Bench::marking();
    bench.command(Key::A);
    assert_eq!(bench.marked(), Some(whole));
    bench.untouched("Ctrl+A");
    bench.h.editor.drop_paint_area();
    bench.command(Key::A);
    assert_eq!(bench.marked(), Some(whole), "with no area before");
    // With the other tools it selects objects, as ever.
    for tool in &ALL[..7] {
        let mut bench = Bench::tool(*tool);
        bench.h.editor.selection.ids.clear();
        bench.command(Key::A);
        assert_eq!(bench.marked(), None, "{tool:?}");
        assert!(!bench.h.editor.selection.ids.is_empty(), "{tool:?}");
    }
    // So it does with the last click in the Hierarchy, and on a piece with no texture.
    let mut bench = Bench::tool(PaintTool::Area);
    bench.click("Objeto: Caixa");
    bench.h.editor.selection.ids.clear();
    bench.command(Key::A);
    assert_eq!(bench.marked(), None, "the Hierarchy");
    assert!(!bench.h.editor.selection.ids.is_empty());
    let mut bench = Bench::with(|project| {
        let piece = project.scenes[0].entity_mut("Outra").unwrap();
        piece.material.texture = None;
    });
    bench.h.editor.select(Some("Outra".into()));
    bench.h.editor.studio.tool = PaintTool::Area;
    bench.rest(2);
    bench.h.editor.selection.ids.clear();
    bench.command(Key::A);
    assert_eq!(bench.marked(), None, "no texture");
    assert!(!bench.h.editor.selection.ids.is_empty());
    // With a button held, and in the Library, nothing is marked.
    let mut bench = Bench::marking();
    let at = bench.at([20, 20]);
    bench.press_at(at);
    bench.command(Key::A);
    bench.release_at(at);
    bench.stays("a button held");
    bench.click_library();
    bench.command(Key::A);
    bench.stays("the Library");
}

#[test]
fn a_text_field_keeps_ctrl_a_and_delete() {
    let mut bench = Bench::marking();
    bench.h.editor.begin_rename();
    bench.rest(3);
    assert!(bench.h.editor.was_typing);
    bench.command(Key::A);
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.stays("the field");
    bench.piece_lives("the field");
    assert_image!(bench.image(), &bench.start);
}

#[test]
fn row_25_the_waiting_texture_is_neither_marked_nor_erased() {
    let mut bench = shared();
    bench.h.editor.select(Some("Outra".into()));
    bench.h.editor.studio.tool = PaintTool::Area;
    bench.rest(2);
    assert!(bench.h.shows("Pintura pausada"));
    bench.drag([1, 1], [8, 8]);
    bench.stays("a drag");
    bench.command(Key::A);
    bench.stays("Ctrl+A");
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.click(options::ERASE);
    bench.stays("Delete and Apagar");
    bench.untouched("it waits");
    assert!(bench.h.editor.scene().entity("Outra").is_some());
    // Once the person chooses, they work.
    bench.h.editor.studio.shared_edit = Some("um".into());
    bench.rest(1);
    bench.h.key(Key::Delete, Modifiers::NONE);
    assert_image!(bench.image(), &bench.erased(area()));
    assert!(bench.h.editor.scene().entity("Outra").is_some());
}

#[test]
fn the_status_line_says_what_the_tool_does_next() {
    let mut bench = Bench::tool(PaintTool::Area);
    let says = |bench: &Bench, title: &str, hint: &str| {
        let (title, hint) = (bench.h.shows(title), bench.h.shows(hint));
        assert!(title && hint, "{:?}", bench.h.texts);
    };
    let idle = "arraste na textura para marcar um retângulo";
    says(&bench, "Seleção de área", idle);
    bench.on_piece();
    bench.rest(1);
    says(&bench, "Seleção de área", ON_PIECE);
    bench.hold([12, 9], [41, 33]);
    bench.rest(1);
    let sized = "Seleção de área · 30 × 25 px";
    says(&bench, sized, "solte para marcar · Esc cancela");
    let at = bench.at([41, 33]);
    bench.release_at(at);
    says(&bench, sized, "arraste por dentro para mover · Esc solta");
    bench.on_piece();
    bench.rest(1);
    says(&bench, sized, ON_PIECE);
}

#[test]
fn the_ants_go_around_the_area_with_every_tool_of_the_pintura_tab_alone() {
    let mut bench = Bench::tool(PaintTool::Brush);
    assert!(bench.dashes().is_empty());
    bench.mark(area());
    let around = super::super::super::box_on_screen(bench.rect(), area(), SIZE).expand(1.);
    for tool in ALL {
        bench.h.editor.studio.tool = tool;
        bench.rest(1);
        let dashes = bench.dashes();
        assert!(dashes.len() > 20, "{tool:?}: {}", dashes.len());
        for point in dashes.iter().flatten() {
            let on_border = around.contains(*point) && !around.shrink(1.).contains(*point);
            assert!(on_border, "{tool:?}: {point}");
        }
    }
    for tab in [StudioTab::Model, StudioTab::Uv, StudioTab::Animation] {
        bench.h.editor.studio.tab = tab;
        bench.rest(2);
        assert!(bench.dashes().is_empty(), "{tab:?}");
    }
    // At the largest zoom only what the panel shows is drawn: a side or two of it, at most.
    bench.h.editor.studio.tab = StudioTab::Paint;
    bench.rest(1);
    let panel = bench.h.control(panel::CANVAS).unwrap();
    // The corner of the area in the middle of the panel.
    let corner = super::super::super::box_on_screen(bench.rect(), area(), SIZE).min;
    let corner_at = panel.center();
    let view = &mut bench.h.editor.studio.view;
    view.pan(panel, SIZE, corner_at - corner);
    let corner = corner_at;
    for _ in 0..40 {
        let view = &mut bench.h.editor.studio.view;
        view.zoom_about(panel, SIZE, corner, 1.25);
    }
    bench.rest(1);
    let most = (panel.width() + panel.height()) / 8. + 4.;
    let dashes = bench.dashes().len();
    assert!(dashes > 20 && (dashes as f32) < most, "{dashes} of {most}");
}

#[test]
fn the_ants_ask_for_eight_frames_a_second_and_none_without_the_focus() {
    /// How many frames a window that only draws when asked gives in two seconds.
    fn frames(bench: &mut Bench) -> usize {
        bench.rest(40);
        let (mut time, mut frames) = (0., 0);
        loop {
            let wait = bench.h.repaint.as_secs_f64().max(1. / 60.);
            time += wait;
            if time > 2. {
                return frames;
            }
            bench.h.frame_after(wait, Vec::new());
            frames += 1;
            assert!(frames < 200);
        }
    }
    let mut bench = Bench::tool(PaintTool::Brush);
    let still = frames(&mut bench);
    bench.mark(area());
    let walking = frames(&mut bench);
    let asked = 2 * ants::PACE as usize;
    assert!(
        (asked - 1..=asked + still + 2).contains(&walking),
        "{walking} with the ants, {still} without"
    );
    // Where they do not show, and with the window behind another, they ask for nothing.
    bench.h.editor.studio.tab = StudioTab::Model;
    assert!(frames(&mut bench) <= still + 1);
    bench.h.editor.studio.tab = StudioTab::Paint;
    bench.h.focused = false;
    assert!(frames(&mut bench) <= still + 1);
}

impl Bench {
    /// The area the last frame of the view showed on the piece: what the editor gave the
    /// renderer, and whether a piece was drawn with it.
    fn darkened(&self) -> Option<PixelBox> {
        let editor = &self.h.editor;
        assert_eq!(editor.renderer.marked_area, None, "only around the render");
        let sent = editor.area_on_piece();
        let drawn = editor.renderer.stats().marked_draws;
        assert_eq!(drawn, u64::from(sent.is_some()), "{sent:?}");
        sent.map(|area| {
            assert_eq!(Some(area.piece), editor.selected);
            area.pixels
        })
    }
}

#[test]
fn the_piece_is_darker_past_the_area_with_every_tool_of_the_pintura_tab_alone() {
    let mut bench = Bench::tool(PaintTool::Brush);
    assert_eq!(bench.darkened(), None);
    bench.mark(area());
    for tool in ALL {
        bench.h.editor.studio.tool = tool;
        bench.rest(1);
        assert_eq!(bench.darkened(), Some(area()), "{tool:?}");
    }
    for tab in [StudioTab::Model, StudioTab::Uv, StudioTab::Animation] {
        bench.h.editor.studio.tab = tab;
        bench.rest(2);
        assert_eq!(bench.darkened(), None, "{tab:?}");
    }
    bench.h.editor.studio.tab = StudioTab::Paint;
    bench.h.editor.set_tab(Tab::Scene);
    bench.rest(2);
    assert_eq!(bench.darkened(), None, "Cena");
    bench.h.editor.set_tab(Tab::Studio);
    bench.rest(2);
    assert_eq!(bench.darkened(), Some(area()), "back");
    for driver in [Driver::Person, Driver::Agent] {
        let scene = bench.h.editor.scene_id.clone();
        bench.h.editor.start_with(&scene, driver).unwrap();
        bench.rest(2);
        assert_eq!(bench.darkened(), None, "a test of the game");
        bench.h.stop_test();
        bench.rest(2);
        bench.h.editor.set_tab(Tab::Studio);
        bench.rest(2);
        assert_eq!(bench.darkened(), Some(area()), "after the test");
    }
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.rest(1);
    assert_eq!((bench.marked(), bench.darkened()), (None, None));
    bench.untouched("looking");
}

#[test]
fn the_frame_that_changes_the_piece_or_the_size_draws_nothing_of_the_old_area() {
    let told = |bench: &Bench| {
        let mut texts = bench.h.texts.iter();
        texts.any(|text| text.starts_with("Seleção de área · 30 ×"))
    };
    let shown = |bench: &Bench| !bench.dashes().is_empty() && told(bench);
    let nothing = |bench: &Bench, what: &str| {
        assert_eq!(bench.marked(), None, "{what}");
        assert!(bench.dashes().is_empty(), "{what}");
        assert_eq!(bench.h.editor.renderer.stats().marked_draws, 0, "{what}");
        assert!(!told(bench), "{what}: {:?}", bench.h.texts);
    };
    // A click on a piece with another texture, in the panel drawn before the Studio.
    let mut bench = Bench::with(|project| {
        // The Hierarchy of the Studio lists the pieces of the model alone.
        project.scenes[0].entity_mut("Outra").unwrap().parent = Some("Caixa".into());
    });
    bench.h.editor.studio.tool = PaintTool::Area;
    bench.mark(area());
    let other = bench.h.control("Objeto: Outra").unwrap().center();
    bench.press_at(other);
    assert!(shown(&bench), "{:?}", bench.h.texts);
    let release = bench.h.button(other, false);
    bench.h.frame(vec![release]);
    assert_eq!(bench.h.editor.selected.as_deref(), Some("Outra"));
    nothing(&bench, "another piece");
    // An undo of the size: the key is read after the area was looked at.
    let mut bench = Bench::marking();
    resize(&mut bench);
    bench.mark(PixelBox::new([1, 1], [30, 20]));
    assert!(shown(&bench), "{:?}", bench.h.texts);
    bench.h.modifiers = Modifiers::COMMAND;
    let undo = bench.h.key_event(Key::Z, true);
    bench.h.frame(vec![undo]);
    assert_eq!(bench.image().size(), SIZE);
    nothing(&bench, "another size");
}

#[test]
fn the_piece_follows_the_rectangle_being_drawn() {
    let mut bench = Bench::marking();
    let drawn = PixelBox::new([45, 5], [60, 20]);
    bench.hold([45, 5], [60, 20]);
    assert_eq!(bench.marked(), Some(area()));
    assert_eq!(bench.darkened(), Some(drawn));
    bench.h.key(Key::Escape, Modifiers::NONE);
    assert_eq!(bench.darkened(), Some(area()), "given up");
    let end = bench.at([60, 20]);
    bench.release_at(end);
    bench.drag([45, 5], [60, 20]);
    assert_eq!(bench.darkened(), Some(drawn));
    bench.untouched("marking");
}

#[test]
fn the_area_darkens_the_selected_piece_where_its_texture_shows() {
    let mut bench = shared();
    bench.mark(area());
    bench.h.editor.select(Some("Outra".into()));
    bench.h.editor.studio.focus = Some("Outra".into());
    bench.rest(2);
    assert_eq!(bench.darkened(), Some(area()), "the other piece");
    for (mode, drawn) in [
        (oxy_render::DisplayMode::Solid, 0),
        (oxy_render::DisplayMode::Wireframe, 0),
        (oxy_render::DisplayMode::Textured, 1),
    ] {
        for edges in [false, true] {
            bench.h.editor.view.studio_display = mode;
            bench.h.editor.view.studio_edges = edges;
            bench.rest(1);
            let stats = bench.h.editor.renderer.stats();
            assert_eq!(stats.marked_draws, drawn, "{mode:?}, {edges}");
        }
    }
}

#[test]
fn a_capture_of_the_window_shows_the_area_as_the_person_sees_it() {
    let mut bench = Bench::marked_bench();
    // Drawn again for the colliders; there is no picture to read without a GPU.
    let capture = json!({"colliders": true});
    let _ = bench.h.agent("screenshot", capture.clone());
    assert_eq!(bench.darkened(), Some(area()));
    let scene = bench.h.editor.scene_id.clone();
    bench.h.editor.start_with(&scene, Driver::Person).unwrap();
    bench.rest(2);
    let _ = bench.h.agent("screenshot", capture);
    assert_eq!(bench.darkened(), None, "the game");
}
