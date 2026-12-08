//! The floating piece in the hands of the person: the pointer, the keys, the buttons of the
//! options row and the status line, with the events of the window.
use super::*;
use crate::{
    app::Gizmo,
    studio::paint::{floating::REDO_NOTICE, options},
    theme,
};
use egui::CursorIcon;

const LIFTED: &str = "Pedaço flutuando · 30 × 25 px";
const PASTED: &str = "Pedaço colado · 30 × 25 px";
const LIFTED_HINT: &str = "Enter pousa · Esc desiste";
const REDO_HINT: &str = "pouse ou desista antes de refazer";

/// What takes the focus off a window in the middle of a drag.
const LOSSES: [(&str, Change); 2] = [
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
];

impl Bench {
    fn press_key(&mut self, key: Key) {
        self.h.key(key, Modifiers::NONE);
    }
    /// Where the top-left pixel of the piece is.
    fn piece_at(&self) -> [i64; 2] {
        self.piece().expect("a piece").0
    }
    /// The button went down on the pixel 20, 20, inside the area, and the piece is at [`TO`]
    /// with it still held.
    fn moving() -> Self {
        let mut bench = Self::lifting();
        bench.hold([20, 20], [28, 25]);
        assert!(bench.dragging());
        assert_eq!(bench.piece_at(), TO);
        bench
    }
    /// The button held since before does nothing until it goes up: no drag, no other piece, and
    /// the area stays.
    fn held_does_nothing(&mut self, what: &str) {
        let (piece, area, steps) = (self.piece(), self.marked(), self.h.steps().0);
        for pixel in [[33, 30], [50, 40], [2, 2]] {
            let at = self.at(pixel);
            self.move_at(at);
            assert!(!self.dragging(), "{what}");
        }
        let at = self.at([2, 2]);
        self.release_at(at);
        let now = (self.piece(), self.marked(), self.h.steps());
        assert_eq!(now, (piece, area, (steps, false)), "{what}");
    }
    /// Piece, area, gizmo, pixels and undo are as the bench of [`Self::lifting`] has them.
    pub(super) fn nothing_lifted(&mut self, what: &str) {
        assert_eq!(self.piece(), None, "{what}");
        self.untouched(what);
        self.stays(what);
    }
    /// Takes the focus of the keyboard to the control of this name, with Tab.
    fn tab_to(&mut self, name: &str) {
        let ctx = self.h.editor.egui_context().clone();
        for _ in 0..400 {
            self.press_key(Key::Tab);
            let on = self.h.control(name).expect(name);
            let focused = ctx.memory(|m| m.focused());
            let focused = focused.and_then(|id| ctx.read_response(id));
            if focused.is_some_and(|it| it.rect.center().distance(on.center()) < 1.) {
                return;
            }
        }
        panic!("{name}: no focus");
    }
    /// The key held down for a few repeats.
    fn held(&mut self, key: Key) {
        for _ in 0..5 {
            let down = self.h.key_event(key, true);
            self.h.frame(vec![down]);
        }
        let up = self.h.key_event(key, false);
        self.h.frame(vec![up]);
        self.rest(2);
    }
    /// Whether the last frame filled the control of this name with the main colour.
    fn is_main(&self, name: &str) -> bool {
        fn find(shape: &egui::Shape, on: Rect) -> bool {
            match shape {
                egui::Shape::Rect(drawn) => {
                    drawn.fill == theme::ACCENT && drawn.rect.center().distance(on.center()) < 2.
                }
                egui::Shape::Vec(shapes) => shapes.iter().any(|shape| find(shape, on)),
                _ => false,
            }
        }
        let on = self.h.control(name).expect(name);
        let mut shapes = self.h.shapes.iter();
        shapes.any(|clipped| find(&clipped.shape, on))
    }
}

#[test]
fn row_14_the_pixel_held_stays_under_the_pointer_at_any_zoom() {
    for steps in [0, 3, 8] {
        let mut bench = Bench::lifting();
        let panel = bench.h.control(panel::CANVAS).unwrap();
        let held = bench.at([25, 20]);
        for _ in 0..steps {
            let view = &mut bench.h.editor.studio.view;
            view.zoom_about(panel, SIZE, held, 1.25);
        }
        bench.rest(1);
        let pixel = |bench: &Bench, at: Pos2| {
            let rect = bench.rect();
            [
                ((at.x - rect.left()) / rect.width() * SIZE[0] as f32).floor() as i64,
                ((at.y - rect.top()) / rect.height() * SIZE[1] as f32).floor() as i64,
            ]
        };
        let grabbed = pixel(&bench, held);
        assert!(area().contains(grabbed[0] as u32, grabbed[1] as u32));
        let expected = |bench: &Bench, at: Pos2| {
            let now = pixel(bench, at);
            [12 + now[0] - grabbed[0], 9 + now[1] - grabbed[1]]
        };
        bench.press_at(held);
        assert_eq!(bench.piece(), None, "a press lifts nothing");
        for by in [vec2(31., 7.), vec2(-12.5, 44.), vec2(60.3, -20.7)] {
            bench.move_at(held + by);
            assert_eq!(bench.piece_at(), expected(&bench, held + by), "{steps}");
            assert!(bench.h.person_editing(), "the drag is a gesture");
        }
        let at = held + vec2(60.3, -20.7);
        // The wheel, and the image taken elsewhere, with the button held.
        let before = bench.rect();
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0., 2.),
            modifiers: Modifiers::NONE,
        };
        bench.h.frame(vec![wheel]);
        bench.rest(20);
        assert!(bench.rect() != before, "{steps}: the wheel zooms");
        assert_eq!(bench.piece_at(), expected(&bench, at), "{steps}: the zoom");
        let before = bench.rect();
        let view = &mut bench.h.editor.studio.view;
        view.pan(panel, SIZE, vec2(-47., 31.));
        bench.rest(1);
        assert!(bench.rect() != before);
        assert_eq!(bench.piece_at(), expected(&bench, at), "{steps}: the pan");
        bench.release_at(at);
        let to = expected(&bench, at);
        let shown = laid(&bench.start, &copied(&bench.start), to, true);
        bench.floats(&shown, "the button up");
        // The next drag takes it from where it is.
        bench.press_at(at);
        bench.move_at(at - vec2(30., 0.));
        assert_eq!(bench.piece_at(), expected(&bench, at - vec2(30., 0.)));
        assert_eq!(bench.piece().unwrap().1, [30, 25]);
    }
}

#[test]
fn a_click_inside_lifts_nothing_and_lands_nothing() {
    let mut bench = Bench::lifting();
    let at = bench.at([20, 20]);
    let click = |bench: &mut Bench| {
        bench.press_at(at);
        bench.move_at(at + vec2(3., 2.));
        bench.release_at(at + vec2(3., 2.));
        let both = vec![bench.h.button(at, true), bench.h.button(at, false)];
        bench.h.frame(both);
        bench.rest(2);
    };
    click(&mut bench);
    bench.nothing_lifted("a click");
    let mut bench = Bench::floating();
    let at = bench.at([25, 20]);
    let moved = bench.moved();
    bench.click_at(at);
    bench.floats(&moved, "a click on the piece");
    click(&mut bench);
    assert_eq!(bench.piece_at(), TO);
}

#[test]
fn a_drag_past_the_edge_keeps_a_pixel_and_comes_back_to_the_pointer() {
    let mut bench = Bench::moving();
    for (to, at) in [
        (pos2(1., 1.), [-29, -24]),
        (pos2(WINDOW.x - 2., WINDOW.y - 2.), [63, 47]),
    ] {
        bench.move_at(to);
        assert_eq!(bench.piece_at(), at);
        let back = bench.at([28, 25]);
        bench.move_at(back);
        assert_eq!(bench.piece_at(), TO);
    }
    // What shows of a piece past the corner is what there is to take it back by.
    bench.move_at(pos2(1., 1.));
    bench.release_at(pos2(1., 1.));
    assert_eq!(bench.marked(), Some(PixelBox::new([0, 0], [0, 0])));
    bench.drag([0, 0], [49, 38]);
    assert_eq!(bench.piece_at(), TO);
    let moved = bench.moved();
    bench.floats(&moved, "back inside");
}

#[test]
fn the_pointer_is_the_one_that_moves_only_over_what_it_would_move() {
    let mut bench = Bench::lifting();
    let cursor = |bench: &mut Bench, pixel: [i64; 2]| {
        let at = bench.at(pixel);
        bench.move_at(at);
        bench.rest(1);
        bench.h.cursor
    };
    assert_eq!(cursor(&mut bench, [20, 20]), CursorIcon::Move);
    assert_eq!(cursor(&mut bench, [50, 40]), CursorIcon::Crosshair);
    // While it moves, also past the image; while a rectangle is drawn, also over the area.
    bench.hold([20, 20], [28, 25]);
    assert_eq!(cursor(&mut bench, [90, 25]), CursorIcon::Move);
    let at = bench.at([28, 25]);
    bench.move_at(at);
    bench.release_at(at);
    assert_eq!(cursor(&mut bench, [45, 36]), CursorIcon::Move, "the piece");
    assert_eq!(cursor(&mut bench, [13, 10]), CursorIcon::Crosshair, "hole");
    bench.press_key(Key::Escape);
    bench.hold([2, 2], [20, 20]);
    assert_eq!(cursor(&mut bench, [22, 20]), CursorIcon::Crosshair);
    bench.press_key(Key::Escape);
    let at = bench.at([22, 20]);
    bench.release_at(at);
    // Alt is the dropper, and another tool has its own.
    bench.h.modifiers = Modifiers::ALT;
    assert_ne!(cursor(&mut bench, [20, 20]), CursorIcon::Move);
    bench.h.modifiers = Modifiers::NONE;
    bench.h.editor.studio.tool = PaintTool::Shapes;
    assert_eq!(cursor(&mut bench, [20, 20]), CursorIcon::Crosshair);
}

#[test]
fn the_ants_go_around_the_piece() {
    let mut bench = Bench::moving();
    // With the pixels, which the panel gets in the next frame.
    bench.rest(1);
    let around = super::super::super::super::box_on_screen(bench.rect(), bench.landed_area(), SIZE);
    let around = around.expand(1.);
    let dashes = bench.dashes();
    assert!(dashes.len() > 20, "{}", dashes.len());
    for point in dashes.iter().flatten() {
        assert!(around.contains(*point) && !around.shrink(1.).contains(*point));
    }
}

#[test]
fn row_01_another_tool_by_key_or_by_button_lands_it() {
    let changes: [(&str, Change); 2] = [
        ("B", |b| b.press_key(Key::B)),
        ("Pincel", |b| b.click("Pincel")),
    ];
    for (what, change) in changes {
        let bench = Bench::only_lands(what, Bench::floating(), change);
        assert_eq!(bench.h.editor.studio.tool, PaintTool::Brush, "{what}");
        assert_eq!(bench.marked(), Some(bench.landed_area()), "{what}");
    }
}

#[test]
fn row_02_enter_lands_it_and_the_area_stays_around_it() {
    let mut bench = Bench::only_lands("Enter", Bench::floating(), |b| b.press_key(Key::Enter));
    let moved = bench.moved();
    bench.shows_image(&moved, "Enter");
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    // Without a piece it does nothing here.
    bench.press_key(Key::Enter);
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
    // Held since before the piece was there, it lands nothing.
    let mut bench = Bench::lifting();
    let held = bench.h.key_event(Key::Enter, true);
    bench.h.frame(vec![held.clone()]);
    bench.press_key(Key::ArrowRight);
    bench.h.frame(vec![held]);
    assert_eq!(bench.piece_at(), [13, 9]);
    // In the same frame as the arrow, each in its turn.
    let mut bench = Bench::lifting();
    let keys = [Key::ArrowRight, Key::Enter].map(|key| bench.h.key_event(key, true));
    bench.h.frame(keys.to_vec());
    assert_eq!(bench.piece(), None);
    let moved = laid(&bench.start, &copied(&bench.start), [13, 9], true);
    assert_image!(bench.image(), &moved);
}

#[test]
fn enter_on_a_control_reached_with_tab_only_lands_the_piece() {
    let mut bench = Bench::floating();
    for _ in 0..3 {
        bench.press_key(Key::Tab);
    }
    assert!(bench.h.keyboard_on_control());
    bench.press_key(Key::Enter);
    bench.rest(2);
    assert_eq!(bench.piece(), None);
    assert_image!(bench.image(), &bench.moved());
    assert!(bench.h.editor.painting_shown(), "no tab was clicked");
    assert_eq!(bench.h.steps(), (1, false));
    // The arrows move the pixels, and not the focus from control to control.
    let mut bench = Bench::floating();
    for _ in 0..3 {
        bench.press_key(Key::Tab);
    }
    for _ in 0..6 {
        bench.press_key(Key::ArrowDown);
        assert!(!bench.h.keyboard_on_control());
    }
    assert_eq!(bench.piece_at(), [TO[0], TO[1] + 6]);
}

#[test]
fn enter_or_space_held_on_a_button_clicks_once() {
    // It lands the piece, and the button does not erase what landed.
    let mut bench = Bench::floating();
    bench.tab_to(options::ERASE);
    bench.held(Key::Enter);
    assert_eq!(bench.piece(), None);
    assert_image!(bench.image(), &bench.moved());
    assert_eq!(bench.h.steps(), (1, false));
    // One paste floats; another would land it, and glass over glass is a step.
    for key in [Key::Enter, Key::Space] {
        let mut bench = Bench::lifting();
        bench.h.frame(vec![Event::Copy]);
        bench.rest(2);
        bench.tab_to(options::PASTE);
        bench.held(key);
        assert_eq!(bench.piece(), Some(([12, 9], [30, 25], false)), "{key:?}");
        assert_eq!(bench.h.steps(), (0, false), "{key:?}");
    }
}

#[test]
fn row_03_a_press_outside_lands_it_and_then_is_a_click_or_a_drag() {
    // A click: the area goes.
    let mut bench = Bench::floating();
    let (moved, outside) = (bench.moved(), bench.at([55, 5]));
    bench.press_at(outside);
    assert_eq!(bench.piece(), None, "at the press");
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    bench.release_at(outside);
    bench.goes("a click");
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
    // A drag: the next area.
    let mut bench = Bench::floating();
    bench.hold([55, 5], [60, 12]);
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    let at = bench.at([60, 12]);
    bench.release_at(at);
    assert_eq!(bench.marked(), Some(PixelBox::new([55, 5], [60, 12])));
    assert_eq!(bench.h.steps(), (1, false));
    // A drag given up: the landed area stays, and nothing is undone.
    let gives: [(&str, Change); 2] = [
        ("Esc", |b| b.press_key(Key::Escape)),
        ("Ctrl+Z", |b| b.command(Key::Z)),
    ];
    for (what, give_up) in gives {
        let mut bench = Bench::floating();
        bench.hold([55, 5], [60, 12]);
        give_up(&mut bench);
        bench.held_does_nothing(what);
        assert_eq!(bench.marked(), Some(bench.landed_area()), "{what}");
        assert_image!(bench.image(), &moved, "{what}");
        assert_eq!(bench.h.steps(), (1, false), "{what}");
    }
    // On the hole of the piece, which is outside of it.
    let mut bench = Bench::floating();
    let hole = bench.at([13, 10]);
    bench.click_at(hole);
    bench.goes("the hole");
    assert_image!(bench.image(), &moved);
}

#[test]
fn rows_04_and_05_the_first_escape_gives_it_up_and_the_next_lets_go_of_the_area() {
    let mut bench = Bench::floating();
    let press = bench.h.key_event(Key::Escape, true);
    for _ in 0..5 {
        bench.h.frame(vec![press.clone()]);
    }
    let up = bench.h.key_event(Key::Escape, false);
    bench.h.frame(vec![up]);
    bench.back("one press, held");
    bench.press_key(Key::Escape);
    bench.goes("the next one");
    bench.untouched("two presses");
    // An Esc of something else leaves it floating.
    let mut bench = Bench::floating();
    let moved = bench.moved();
    bench.click("Textura");
    bench.press_key(Key::Escape);
    bench.rest(20);
    bench.floats(&moved, "a menu");
    bench.h.editor.begin_rename();
    bench.rest(3);
    bench.press_key(Key::Escape);
    bench.floats(&moved, "a text field");
}

#[test]
fn what_gives_it_up_in_the_middle_of_a_move_does_nothing_else() {
    let ways: [(&str, Change); 3] = [
        ("Esc", |b| b.press_key(Key::Escape)),
        ("Ctrl+Z", |b| b.command(Key::Z)),
        ("Ctrl+Z, held", |b| {
            let modifiers = Modifiers::COMMAND | Modifiers::CTRL;
            let before = std::mem::replace(&mut b.h.modifiers, modifiers);
            for _ in 0..5 {
                let press = b.h.key_event(Key::Z, true);
                b.h.frame(vec![press]);
            }
            let release = b.h.key_event(Key::Z, false);
            b.h.frame(vec![release]);
            b.h.modifiers = before;
        }),
    ];
    for (what, give_up) in ways {
        let mut bench = Bench::moving();
        give_up(&mut bench);
        assert_eq!(bench.piece(), None, "{what}");
        bench.held_does_nothing(what);
        bench.back(what);
        // The next press moves again.
        bench.drag([20, 20], [28, 25]);
        assert_eq!(bench.piece_at(), TO, "{what}");
    }
    // With a step before it, which stays.
    for (what, give_up) in ways {
        let mut bench = Bench::lifting();
        bench.press_key(Key::Delete);
        let erased = bench.image().clone();
        bench.mark(PixelBox::new([0, 0], [20, 20]));
        bench.hold([5, 5], [40, 20]);
        assert!(bench.piece().is_some());
        give_up(&mut bench);
        bench.held_does_nothing(what);
        assert_image!(bench.image(), &erased, "{what}");
        assert_eq!(bench.h.steps(), (1, false), "{what}");
    }
}

#[test]
fn ctrl_y_in_the_middle_of_a_move_only_says_that_it_waits() {
    let mut bench = Bench::moving();
    bench.command(Key::Y);
    assert!(bench.dragging());
    bench.rest(1);
    assert!(bench.h.shows(REDO_HINT), "{:?}", bench.h.texts);
    let at = bench.at([30, 25]);
    bench.move_at(at);
    assert_eq!(bench.piece_at(), [22, 14]);
    bench.release_at(at);
    assert_eq!(bench.piece_at(), [22, 14]);
    bench.untouched("Ctrl+Y");
}

#[test]
fn enter_in_the_middle_of_a_move_lands_it_where_it_is() {
    let mut bench = Bench::moving();
    bench.press_key(Key::Enter);
    assert_eq!(bench.piece(), None);
    bench.held_does_nothing("Enter");
    assert_image!(bench.image(), &bench.moved());
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
}

#[test]
fn losing_the_focus_stops_the_move_and_the_piece_floats_on() {
    for (what, lose) in LOSSES {
        let mut bench = Bench::moving();
        let moved = bench.moved();
        lose(&mut bench);
        assert!(!bench.dragging(), "{what}");
        assert_eq!(bench.piece_at(), TO, "{what}");
        bench.held_does_nothing(what);
        bench.floats(&moved, what);
        // Where it stopped is where the next drag takes it from.
        bench.drag([28, 25], [38, 30]);
        assert_eq!(bench.piece_at(), [30, 19], "{what}");
        // Esc and Enter with the button still down after it.
        let ends: [(Key, bool); 2] = [(Key::Escape, false), (Key::Enter, true)];
        for (key, lands) in ends {
            let mut bench = Bench::moving();
            lose(&mut bench);
            bench.press_key(key);
            assert_eq!(bench.piece(), None, "{what}, {key:?}");
            bench.held_does_nothing(what);
            let image = if lands { &moved } else { &bench.start };
            assert_image!(bench.image(), image, "{what}, {key:?}");
        }
    }
    // A press with no release before it: the drag ends there and that press is another one.
    let mut bench = Bench::moving();
    let at = bench.at([30, 20]);
    let press = bench.h.button(at, true);
    bench.h.frame(vec![press]);
    assert_eq!(bench.piece_at(), TO);
    bench.release_at(at);
    let moved = bench.moved();
    bench.floats(&moved, "a release nobody saw");
}

#[test]
fn a_save_in_the_middle_of_a_move_lands_it_and_ends_the_drag() {
    let saves: [(&str, Change); 2] = [
        ("Ctrl+S", |b| b.command(Key::S)),
        ("an agent's save", |b| {
            assert!(b.h.editor.save_from("Agente: "));
        }),
    ];
    for (what, save) in saves {
        let mut bench = Bench::moving();
        save(&mut bench);
        assert_eq!(bench.piece(), None, "{what}");
        bench.held_does_nothing(what);
        let moved = bench.moved();
        assert_image!(bench.image(), &moved, "{what}");
        let file = bench.root.join(SAVE);
        assert_image!(PaintImage::load(&file).unwrap(), moved, "{what}");
        assert!(!bench.h.unsaved(), "{what}");
        assert_eq!(bench.h.steps(), (1, false), "{what}");
        assert_eq!(bench.h.undo_label(), Some(MOVE_STEP), "{what}");
        assert_eq!(bench.marked(), Some(bench.landed_area()), "{what}");
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start, "{what}");
    }
}

#[test]
fn an_agent_that_paints_in_the_middle_of_a_move_gives_it_up() {
    let mut bench = Bench::moving();
    bench.agent_apply(json!([{"op": "paint", "entity": "Caixa", "steps": [
        {"type": "rect", "from": [0, 0], "to": [5, 5], "color": "#C81E3C"}
    ]}]));
    assert_eq!(bench.piece(), None);
    let painted = bench.image().clone();
    bench.held_does_nothing("an agent");
    assert_image!(bench.image(), &painted);
    assert_eq!(bench.console(AGENT_CHANGED), 1);
    bench.stays("an agent");
}

#[test]
fn the_other_keys_wait_for_the_button() {
    let mut bench = Bench::moving();
    for key in [
        Key::ArrowLeft,
        Key::H,
        Key::V,
        Key::R,
        Key::Delete,
        Key::B,
        Key::W,
    ] {
        bench.press_key(key);
        assert_eq!(bench.piece(), Some((TO, [30, 25], true)), "{key:?}");
        assert!(bench.dragging(), "{key:?}");
    }
    bench.command(Key::A);
    assert!(bench.dragging(), "Ctrl+A");
    let (at, moved) = (bench.at([28, 25]), bench.moved());
    bench.release_at(at);
    bench.floats(&moved, "the keys");
    // Before the first movement there is no piece, and they lift none.
    let mut bench = Bench::lifting();
    let at = bench.at([20, 20]);
    bench.press_at(at);
    for key in [Key::ArrowLeft, Key::R, Key::Enter] {
        bench.press_key(key);
    }
    bench.release_at(at);
    bench.nothing_lifted("a press");
}

#[test]
fn row_14_the_arrows_take_it_one_pixel_or_eight_and_repeat() {
    let mut bench = Bench::lifting();
    let mut at = [12, 9];
    for (key, by) in [
        (Key::ArrowRight, [1, 0]),
        (Key::ArrowDown, [0, 1]),
        (Key::ArrowLeft, [-1, 0]),
        (Key::ArrowUp, [0, -1]),
        (Key::ArrowRight, [1, 0]),
    ] {
        for (modifiers, far) in [(Modifiers::NONE, 1), (Modifiers::SHIFT, 8)] {
            bench.h.key(key, modifiers);
            at = [at[0] + by[0] * far, at[1] + by[1] * far];
            assert_eq!(bench.piece_at(), at, "{key:?} {modifiers:?}");
        }
        for modifiers in [Modifiers::ALT, Modifiers::COMMAND | Modifiers::CTRL] {
            bench.h.key(key, modifiers);
            assert_eq!(bench.piece_at(), at, "{key:?} {modifiers:?}");
        }
    }
    assert_eq!(at, [21, 9]);
    let shown = laid(&bench.start, &copied(&bench.start), at, true);
    bench.floats(&shown, "the arrows");
    // Held, it goes on until the edge leaves a pixel.
    let press = bench.h.key_event(Key::ArrowRight, true);
    for step in 1..=5 {
        bench.h.frame(vec![press.clone()]);
        assert_eq!(bench.piece_at(), [21 + step, 9]);
    }
    for _ in 0..60 {
        bench.h.frame(vec![press.clone()]);
    }
    assert_eq!(bench.piece_at(), [63, 9]);
    let up = bench.h.key_event(Key::ArrowRight, false);
    bench.h.frame(vec![up]);
    bench.press_key(Key::ArrowLeft);
    assert_eq!(bench.piece_at(), [62, 9], "no press was kept past the edge");
    // The view of the piece stays where it was.
    bench.untouched("the arrows");
    assert_eq!(bench.h.editor.selected.as_deref(), Some("Caixa"));
}

#[test]
fn row_14_h_v_and_r_once_for_each_press() {
    type Act = fn(&mut PixelPiece);
    let letters: [(Key, &str, Act, [i64; 2]); 3] = [
        (
            Key::H,
            options::FLIP_ACROSS,
            |p| p.flip(Flip::Horizontal),
            [12, 9],
        ),
        (
            Key::V,
            options::FLIP_DOWN,
            |p| p.flip(Flip::Vertical),
            [12, 9],
        ),
        (Key::R, options::TURN, |p| p.turn(1), [14, 7]),
    ];
    for (key, button, act, at) in letters {
        for by_button in [false, true] {
            let mut bench = Bench::lifting();
            if by_button {
                bench.click(button);
            } else {
                let press = bench.h.key_event(key, true);
                for _ in 0..4 {
                    bench.h.frame(vec![press.clone()]);
                }
                let up = bench.h.key_event(key, false);
                bench.h.frame(vec![up]);
            }
            let mut piece = copied(&bench.start);
            act(&mut piece);
            let what = format!("{button}, by button: {by_button}");
            assert_eq!(bench.piece(), Some((at, piece.size(), true)), "{what}");
            let shown = laid(&bench.start, &piece, at, true);
            bench.floats(&shown, &what);
            for modifiers in [Modifiers::SHIFT, Modifiers::ALT] {
                bench.h.key(key, modifiers);
                assert_eq!(bench.piece_at(), at, "{what}, {modifiers:?}");
            }
            bench.floats(&shown, &what);
            bench.press_key(Key::Enter);
            assert_image!(bench.image(), &shown, "{what}");
            assert_eq!(bench.h.undo_label(), Some(MOVE_STEP), "{what}");
        }
    }
}

#[test]
fn r_changes_the_gizmo_only_without_selecionar_area() {
    let gizmo = |bench: &mut Bench| {
        bench.h.editor.transform_ui.gizmo = Gizmo::Move;
        bench.press_key(Key::R);
        bench.h.editor.transform_ui.gizmo == Gizmo::Scale
    };
    let mut bench = Bench::lifting();
    assert!(!gizmo(&mut bench), "with an area");
    assert!(bench.piece().is_some());
    assert!(!gizmo(&mut bench), "with a piece");
    bench.press_key(Key::Escape);
    bench.press_key(Key::Escape);
    assert_eq!((bench.piece(), bench.marked()), (None, None));
    assert!(!gizmo(&mut bench), "without an area");
    bench.click("Objeto: Caixa");
    assert!(!gizmo(&mut bench), "the Hierarchy");
    bench.untouched("R");
    for tool in [PaintTool::Brush, PaintTool::Shapes, PaintTool::Select] {
        let mut bench = Bench::tool(tool);
        bench.mark(area());
        assert!(gizmo(&mut bench), "{tool:?}");
        bench.nothing_lifted("another tool");
    }
    let mut bench = Bench::lifting();
    bench.h.editor.studio.tab = StudioTab::Model;
    bench.rest(1);
    assert!(gizmo(&mut bench), "Modelagem");
}

#[test]
fn the_other_tools_leave_the_keys_of_the_piece_alone() {
    for tool in [PaintTool::Brush, PaintTool::Gradient, PaintTool::Select] {
        let mut bench = Bench::lifting();
        bench.h.editor.studio.tool = tool;
        bench.rest(1);
        for key in [Key::ArrowLeft, Key::H, Key::V, Key::R, Key::Enter] {
            bench.press_key(key);
            bench.nothing_lifted(&format!("{tool:?} {key:?}"));
        }
        assert!(!bench.h.shows(options::LAND), "{tool:?}");
    }
    // Without an area there is nothing to lift.
    let mut bench = Bench::tool(PaintTool::Area);
    for key in [Key::ArrowLeft, Key::H, Key::V, Key::R, Key::Enter] {
        bench.press_key(key);
        assert_eq!((bench.piece(), bench.marked()), (None, None), "{key:?}");
    }
    bench.untouched("no area");
}

#[test]
fn the_keys_are_of_the_panel_the_field_the_menu_or_the_dialog_in_use() {
    let keys = [Key::ArrowLeft, Key::H, Key::V, Key::R, Key::Enter];
    let places: [(&str, Change); 5] = [
        ("the Hierarchy", |b| b.click("Objeto: Caixa")),
        ("the Library", Bench::click_library),
        ("a text field", |b| {
            b.h.editor.begin_rename();
            b.rest(3);
            assert!(b.h.editor.was_typing);
        }),
        ("a menu", |b| b.click("Textura")),
        ("a dialog", |b| {
            b.press_key(Key::F1);
            b.rest(3);
        }),
    ];
    for (what, go) in places {
        let mut bench = Bench::floating();
        let moved = bench.moved();
        go(&mut bench);
        for key in keys {
            // Enter ends what is being typed or chosen there.
            if key == Key::Enter && what == "a menu" {
                continue;
            }
            bench.press_key(key);
            assert_eq!(bench.piece(), Some((TO, [30, 25], true)), "{what} {key:?}");
        }
        assert_image!(bench.image(), &bench.start, "{what}");
        bench.shows_image(&moved, what);
    }
    // A click back on the texture, on the piece, gives them to it again.
    let mut bench = Bench::floating();
    bench.click("Objeto: Caixa");
    let at = bench.at([25, 20]);
    bench.click_at(at);
    bench.press_key(Key::ArrowLeft);
    assert_eq!(bench.piece_at(), [19, 14]);
    // The Console reads no key: after a click on it they are still the piece's.
    bench.click_library();
    let panel = bench.h.control("Painel da Biblioteca").unwrap();
    bench.h.editor.show_dock(crate::app::DockTab::Console);
    bench.rest(20);
    bench.click_at(panel.max - vec2(30., 12.));
    bench.press_key(Key::ArrowLeft);
    assert_eq!(bench.piece_at(), [18, 14]);
    bench.press_key(Key::Enter);
    assert_eq!(bench.piece(), None);
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
}

#[test]
fn rows_12_and_18_delete_and_ctrl_a_after_a_drag() {
    let mut bench = Bench::moving();
    let at = bench.at([28, 25]);
    bench.release_at(at);
    bench.click(options::ERASE);
    assert_eq!(bench.piece(), None);
    let mut hole = bench.start.clone();
    hole.fill_mask(&area().mask(SIZE).unwrap(), [0; 4]).unwrap();
    assert_image!(bench.image(), &hole);
    assert_eq!(bench.h.undo_label(), Some(ERASE_STEP));
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    assert!(bench.h.editor.scene().entity("Caixa").is_some());
    let mut bench = Bench::moving();
    bench.release_at(at);
    bench.command(Key::A);
    assert_image!(bench.image(), &bench.moved());
    assert_eq!(bench.marked(), Some(PixelBox::image(SIZE)));
    // The whole image moves by its inside.
    bench.drag([30, 30], [40, 30]);
    assert_eq!(bench.piece(), Some(([10, 0], SIZE, true)));
}

#[test]
fn rows_15_and_16_the_middle_button_and_the_lock_of_the_faces_keep_it_floating() {
    let mut bench = Bench::floating();
    let moved = bench.moved();
    let (from, before) = (bench.at([25, 20]), bench.rect());
    let middle = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Middle,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for _ in 0..4 {
        let panel = bench.h.control(panel::CANVAS).unwrap();
        bench.h.editor.studio.view.step(panel, SIZE, true);
    }
    bench.move_at(from);
    bench.h.frame(vec![middle(from, true)]);
    bench.move_at(from + vec2(30., 10.));
    bench.h.frame(vec![middle(from + vec2(30., 10.), false)]);
    assert!(bench.rect() != before);
    assert_eq!(bench.piece_at(), TO);
    bench.floats(&moved, "the middle button");
    // With faces selected and the lock on, the whole rectangle is lifted.
    let mut bench = Bench::lifting();
    let faces = bench.faces();
    bench.h.editor.select_mesh_faces(faces[..1].to_vec());
    bench.h.editor.studio.options.face_lock = true;
    bench.rest(1);
    bench.drag([20, 20], [28, 25]);
    bench.floats(&moved, "locked faces");
}

#[test]
fn row_25_nothing_moves_while_the_shared_texture_waits() {
    let mut bench = shared();
    bench.h.editor.select(Some("Outra".into()));
    bench.h.editor.studio.tool = PaintTool::Area;
    bench.rest(2);
    assert!(bench.h.shows("Pintura pausada"));
    bench.drag([20, 20], [28, 25]);
    assert_eq!(bench.h.cursor, CursorIcon::Crosshair);
    for key in [Key::ArrowLeft, Key::H, Key::V, Key::R, Key::Enter] {
        bench.press_key(key);
    }
    for button in [options::TURN, options::FLIP_ACROSS, options::FLIP_DOWN] {
        bench.click(button);
    }
    bench.nothing_lifted("it waits");
    // Another object that begins to use the texture with the pixels in the air.
    let mut bench = Bench::floating();
    let other = bench.h.editor.scene_mut().entity_mut("Outra").unwrap();
    other.material.texture = Some("um".into());
    bench.rest(1);
    bench.drag([28, 25], [40, 30]);
    bench.press_key(Key::ArrowLeft);
    bench.press_key(Key::R);
    assert_eq!(bench.piece(), Some((TO, [30, 25], true)));
    bench.press_key(Key::Escape);
    assert_eq!(bench.piece(), None, "it may still be given up");
    assert_image!(bench.image(), &bench.start);
}

#[test]
fn the_buttons_work_when_they_have_what_to_work_on() {
    let all = [
        options::ERASE,
        options::TURN,
        options::FLIP_ACROSS,
        options::FLIP_DOWN,
        options::LAND,
        options::GIVE_UP,
    ];
    let mut bench = Bench::tool(PaintTool::Area);
    for button in all {
        bench.click(button);
        assert_eq!(bench.piece(), None, "{button}");
    }
    bench.untouched("no area");
    bench.mark(area());
    for button in [options::LAND, options::GIVE_UP] {
        bench.click(button);
        bench.nothing_lifted(button);
    }
    assert!(!bench.is_main(options::LAND));
    let mut bench = Bench::floating();
    assert!(bench.is_main(options::LAND));
    for button in &all[..4] {
        assert!(!bench.is_main(button), "{button}");
    }
    bench.click(options::GIVE_UP);
    bench.back("Desistir");
    let mut bench = Bench::only_lands(options::LAND, Bench::floating(), |b| b.click(options::LAND));
    bench.rest(2);
    assert!(!bench.is_main(options::LAND));
    assert_eq!(bench.marked(), Some(bench.landed_area()));
}

#[test]
fn the_status_line_tells_the_piece() {
    let mut bench = Bench::lifting();
    let says = |bench: &mut Bench, title: &str, hint: &str| {
        bench.rest(1);
        let both = bench.h.shows(title) && bench.h.shows(hint);
        assert!(both, "{title} {hint}: {:?}", bench.h.texts);
    };
    let resting = "arraste por dentro para mover · Esc solta";
    says(&mut bench, "Seleção de área · 30 × 25 px", resting);
    bench.hold([20, 20], [28, 25]);
    says(&mut bench, LIFTED, LIFTED_HINT);
    // The size is of the whole piece, also with a part of it past the edge.
    let corner = pos2(WINDOW.x - 2., WINDOW.y - 2.);
    bench.move_at(corner);
    bench.release_at(corner);
    says(&mut bench, LIFTED, LIFTED_HINT);
    bench.on_piece();
    says(&mut bench, LIFTED, LIFTED_HINT);
    bench.press_key(Key::R);
    says(&mut bench, "Pedaço flutuando · 25 × 30 px", LIFTED_HINT);
    bench.press_key(Key::Escape);
    let piece = copied(&bench.start);
    bench.h.editor.paste_paint_piece(piece, TO);
    let pasted = "arraste até o lugar · Enter pousa · Esc desiste";
    says(&mut bench, PASTED, pasted);
}

#[test]
fn row_07_the_notice_of_the_redo_goes_with_the_next_press_or_after_four_seconds() {
    let undone = || {
        let mut bench = Bench::lifting();
        bench.press_key(Key::Delete);
        bench.command(Key::Z);
        bench.untouched("undone");
        bench.press_key(Key::ArrowRight);
        bench
    };
    let asks: [(&str, Change); 3] = [
        ("Ctrl+Y", |b| b.command(Key::Y)),
        ("Ctrl+Shift+Z", |b| {
            b.h.key(
                Key::Z,
                Modifiers::COMMAND | Modifiers::CTRL | Modifiers::SHIFT,
            );
        }),
        ("Refazer", |b| b.click("Refazer")),
    ];
    let ends: [(&str, Change); 3] = [
        ("a key", |b| b.press_key(Key::ArrowLeft)),
        ("a button", |b| {
            let at = b.at([25, 20]);
            b.press_at(at);
            b.rest(1);
        }),
        ("four seconds", |b| {
            b.h.frame_after(REDO_NOTICE + 0.1, Vec::new());
            b.rest(1);
        }),
    ];
    let dot = |bench: &Bench| bench.h.editor.paint_status(|_, _| true).0;
    let waits = |bench: &Bench| {
        bench.h.shows(REDO_HINT) && bench.h.shows(LIFTED) && dot(bench) == theme::WARNING
    };
    for (what, ask) in asks {
        for (end, finish) in ends {
            let mut bench = undone();
            ask(&mut bench);
            bench.rest(1);
            assert!(waits(&bench), "{what}: {:?}", bench.h.texts);
            assert_eq!(bench.piece_at(), [13, 9], "{what}");
            bench.untouched(what);
            // The pointer alone, and the time before the end, leave it there.
            let at = bench.at([50, 40]);
            bench.move_at(at);
            bench.h.frame_after(REDO_NOTICE - 1., Vec::new());
            assert!(waits(&bench), "{what}");
            assert!(bench.h.repaint.as_secs_f64() <= 1., "a frame to end it");
            finish(&mut bench);
            assert!(!bench.h.shows(REDO_HINT), "{what}, {end}");
            assert!(bench.h.shows(LIFTED_HINT), "{what}, {end}");
            assert_eq!(dot(&bench), egui::Color32::WHITE, "{what}, {end}");
        }
    }
    // The redo is still there once the piece went.
    let mut bench = undone();
    bench.command(Key::Y);
    bench.press_key(Key::Escape);
    bench.back("given up");
    bench.command(Key::Y);
    assert!(bench.image() != &bench.start);
}
