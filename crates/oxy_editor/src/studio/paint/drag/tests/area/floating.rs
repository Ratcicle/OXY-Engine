//! The floating piece in the whole editor: what the screen gets while the document knows nothing
//! of it, its moves, how it lands, how it is given up, and who does either. The tests named after
//! a row follow the column "O pedaço" of the table of states the person approved. Most of these
//! call what the gestures and the keys do; `moving` and `clipboard` go through the events of the
//! window.
use super::*;
use crate::studio::paint::{
    area::ERASE_STEP,
    floating::{AGENT_CHANGED, FILE_CHANGED, MOVE_STEP, PASTE_STEP, TEXTURE_GONE},
};
use oxy_core::painting::{Flip, PasteMode, PixelPiece};

mod clipboard;
mod moving;

/// Where most tests take the piece: half over its own hole.
const TO: [i64; 2] = [20, 14];
const SAVE: &str = "Imagens/um.png";

/// Every alpha, the colour under a wholly transparent pixel too.
fn glass() -> PaintImage {
    let mut image = pattern();
    for (index, pixel) in image.pixels.chunks_exact_mut(4).enumerate() {
        pixel[3] = [0, 1, 77, 128, 200, 254, 255][index % 7];
    }
    image
}

/// The pixels of [`area`], as the memory of a copy has them.
fn copied(image: &PaintImage) -> PixelPiece {
    PixelPiece::take(image, area(), None).unwrap()
}

/// `piece` laid over `image` at `at`, off the hole it left when `lifted`.
fn laid(image: &PaintImage, piece: &PixelPiece, at: [i64; 2], lifted: bool) -> PaintImage {
    let mut image = image.clone();
    let mode = if lifted {
        piece.clear_origin(&mut image, None).unwrap();
        PasteMode::Moved
    } else {
        PasteMode::Over
    };
    piece.paste(&mut image, at, mode, None).unwrap();
    image
}

impl Bench {
    /// Selecionar área over an image of glass, as saved, with an area marked.
    fn lifting() -> Self {
        Self::lifting_with(|_| {})
    }
    fn lifting_with(change: impl FnOnce(&mut Project)) -> Self {
        let mut bench = Self::with(change);
        bench.start = glass();
        bench.start.save(&bench.root.join(SAVE)).unwrap();
        bench.h.key(Key::F5, Modifiers::NONE);
        bench.h.editor.studio.tool = PaintTool::Area;
        bench.rest(2);
        bench.untouched("the bench");
        bench.h.editor.console.messages.clear();
        bench.mark(area());
        bench
    }
    /// The same with the pixels of the area lifted and taken to [`TO`].
    fn floating() -> Self {
        Self::floating_with(|_| {})
    }
    fn floating_with(change: impl FnOnce(&mut Project)) -> Self {
        let mut bench = Self::lifting_with(change);
        assert!(bench.h.editor.move_paint_piece(TO));
        bench.rest(1);
        bench
    }
    fn piece(&self) -> Option<([i64; 2], [u32; 2], bool)> {
        self.h.editor.qa_paint_piece()
    }
    /// The image with the piece landed at [`TO`].
    fn moved(&self) -> PaintImage {
        laid(&self.start, &copied(&self.start), TO, true)
    }
    /// What everything that draws the texture "um" was sent last is `image`.
    fn shows_image(&self, image: &PaintImage, what: &str) {
        let editor = &self.h.editor;
        let panel = editor.studio.texture.as_ref().expect(what).id();
        let sent = egui::ColorImage::from_rgba_unmultiplied(
            image.size().map(|side| side as usize),
            &image.pixels,
        );
        assert!(
            self.h.uploaded(panel) == Some(&sent),
            "{what}: the texture panel"
        );
        self.draws_image(image, what);
    }
    /// The renderer and the game interface alone, with the panel out of the screen.
    fn draws_image(&self, image: &PaintImage, what: &str) {
        let editor = &self.h.editor;
        let sent = Some(&image.pixels[..]);
        assert!(
            editor.renderer.texture_override("um") == sent,
            "{what}: the renderer"
        );
        assert!(
            editor.play.game_ui.texture_override("um") == sent,
            "{what}: the game interface"
        );
    }
    /// A piece floats, the screen shows `shown`, and nothing else in the editor knows.
    fn floats(&mut self, shown: &PaintImage, what: &str) {
        self.rest(2);
        assert!(self.piece().is_some(), "{what}");
        self.shows_image(shown, what);
        self.untouched(what);
        assert!(!self.h.unsaved(), "{what}");
        assert!(!self.h.person_editing(), "{what}");
        assert_eq!(self.h.editor.area_on_piece(), None, "{what}");
    }
    /// The piece went back: the document is as it was, and the screen shows it.
    fn back(&mut self, what: &str) {
        self.rest(2);
        assert_eq!(self.piece(), None, "{what}");
        self.untouched(what);
        assert!(!self.h.unsaved(), "{what}");
        self.shows_image(&self.start, what);
        self.stays(what);
    }
    fn console(&self, line: &str) -> usize {
        let messages = self.h.editor.console.messages.iter();
        messages.filter(|told| told.contains(line)).count()
    }
    /// `change` lands the piece on the texture it was over, in the first step after it, with
    /// nothing in the Console about pixels going back.
    fn lands(what: &str, mut bench: Bench, change: Change) -> Bench {
        let moved = bench.moved();
        change(&mut bench);
        assert_eq!(bench.piece(), None, "{what}: at once");
        assert_image!(bench.image(), &moved, "{what}: at once");
        bench.rest(2);
        assert_image!(bench.image(), &moved, "{what}");
        assert!(!bench.h.steps().1, "{what}");
        for line in [AGENT_CHANGED, FILE_CHANGED, TEXTURE_GONE] {
            assert_eq!(bench.console(line), 0, "{what}: {line}");
        }
        bench
    }
    /// [`Self::lands`] when the landing is all there is to undo.
    fn only_lands(what: &str, bench: Bench, change: Change) -> Bench {
        let bench = Self::lands(what, bench, change);
        assert_eq!(bench.h.steps(), (1, false), "{what}");
        assert_eq!(bench.h.undo_label(), Some(MOVE_STEP), "{what}");
        bench
    }
    fn landed_area(&self) -> PixelBox {
        let last = [0, 1].map(|axis| TO[axis] as u32 + [30, 25][axis] - 1);
        PixelBox::new([20, 14], last)
    }
}

#[test]
fn a_floating_piece_is_on_the_screen_and_nowhere_else() {
    let mut bench = Bench::lifting();
    bench.h.editor.lift_paint_piece();
    let in_place = bench.start.clone();
    bench.floats(&in_place, "lifted, still in its place");
    bench.stays("around it");
    assert_eq!(bench.piece(), Some(([12, 9], [30, 25], true)));
    bench.h.editor.move_paint_piece(TO);
    let moved = bench.moved();
    bench.floats(&moved, "moved");
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    assert!(moved != bench.start);
    // Where it was is transparent, and it lies over what was there.
    assert_eq!(moved.pixel(12, 9), [0; 4]);
    // Nothing is sent again at rest, nor for a move to where it is.
    let sent = bench.h.editor.studio.canvas_uploads;
    bench.rest(10);
    bench.h.editor.move_paint_piece(TO);
    bench.rest(2);
    assert_eq!(bench.h.editor.studio.canvas_uploads, sent);
    bench.h.editor.move_paint_piece([21, 14]);
    bench.rest(5);
    assert_eq!(bench.h.editor.studio.canvas_uploads, sent + 1);
}

#[test]
fn the_composition_follows_any_path_and_is_what_lands() {
    for lifted in [true, false] {
        let mut bench = Bench::lifting();
        let mut piece = copied(&bench.start);
        if !lifted {
            assert!(bench.h.editor.paste_paint_piece(piece.clone(), [3, 2]));
        }
        let editor = &mut bench.h.editor;
        editor.move_paint_piece([50, 40]);
        editor.flip_paint_piece(Flip::Horizontal);
        piece.flip(Flip::Horizontal);
        editor.move_paint_piece([-20, -9]);
        editor.move_paint_piece([15, 12]);
        editor.turn_paint_piece();
        piece.turn(1);
        // Thirty by twenty-five turned about its middle.
        let at = [17, 10];
        assert_eq!(bench.piece(), Some((at, [25, 30], lifted)));
        let shown = laid(&bench.start, &piece, at, lifted);
        bench.floats(&shown, "after the path");
        assert!(bench.h.editor.land_paint_piece());
        bench.rest(2);
        assert_image!(bench.image(), &shown, "landed");
        bench.shows_image(&shown, "landed");
        assert_eq!(bench.h.steps(), (1, false));
        let step = if lifted { MOVE_STEP } else { PASTE_STEP };
        assert_eq!(bench.h.undo_label(), Some(step));
        assert!(bench.h.unsaved());
        let around = PixelBox::new([17, 10], [41, 39]);
        assert_eq!(bench.marked(), Some(around));
        assert!(bench.h.editor.area_on_piece().is_some(), "darker again");
        // The undo and the redo of a landing, byte for byte, with the area where it is.
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start, "undone");
        bench.shows_image(&bench.start, "undone");
        assert!(!bench.h.unsaved());
        bench.command(Key::Y);
        assert_image!(bench.image(), &shown, "done again");
        bench.shows_image(&shown, "done again");
        assert_eq!(bench.marked(), Some(around));
    }
}

#[test]
fn a_move_is_exact_pixel_by_pixel_over_its_own_hole() {
    // Opaque pixels, so what is expected is written here and not by the core.
    let mut bench = Bench::tool(PaintTool::Area);
    bench.mark(area());
    bench.h.editor.move_paint_piece([15, 10]);
    let mut expected = bench.start.clone();
    for y in 9..=34 {
        for x in 12..=44 {
            let from_piece = x >= 15 && y >= 10;
            let hole = area().contains(x, y);
            if from_piece {
                expected.set_pixel(x, y, bench.start.pixel(x - 3, y - 1));
            } else if hole {
                expected.set_pixel(x, y, [0; 4]);
            }
        }
    }
    bench.floats(&expected, "overlapping");
    bench.h.editor.land_paint_piece();
    assert_image!(bench.image(), &expected);
}

#[test]
fn a_landing_that_changes_no_pixel_leaves_no_step() {
    let there_and_back: [(&str, Change); 5] = [
        ("lifted alone", |b| {
            assert!(b.h.editor.lift_paint_piece());
        }),
        ("there and back", |b| {
            b.h.editor.move_paint_piece([50, 40]);
            b.h.editor.move_paint_piece([12, 9]);
        }),
        ("four turns", |b| {
            for _ in 0..4 {
                b.h.editor.turn_paint_piece();
            }
        }),
        ("mirrored twice", |b| {
            for flip in [Flip::Horizontal, Flip::Vertical] {
                b.h.editor.flip_paint_piece(flip);
                b.h.editor.flip_paint_piece(flip);
            }
        }),
        ("a half turn and two mirrors", |b| {
            b.h.editor.turn_paint_piece();
            b.h.editor.turn_paint_piece();
            b.h.editor.flip_paint_piece(Flip::Horizontal);
            b.h.editor.flip_paint_piece(Flip::Vertical);
        }),
    ];
    for (what, change) in there_and_back {
        let mut bench = Bench::lifting();
        change(&mut bench);
        bench.rest(1);
        assert!(bench.h.editor.land_paint_piece(), "{what}");
        bench.back(what);
        bench.command(Key::Z);
        bench.untouched(what);
    }
    // Opaque pixels pasted where they were copied.
    let mut bench = Bench::tool(PaintTool::Area);
    let piece = copied(&bench.start);
    assert!(bench.h.editor.paste_paint_piece(piece, [12, 9]));
    assert!(bench.h.editor.land_paint_piece());
    bench.back("pasted over itself");
}

#[test]
fn a_move_of_transparent_pixels_alone_leaves_no_step() {
    // A colour nobody sees under them, as the background of many a PNG has.
    let mut bench = Bench::lifting();
    let empty = area().mask(SIZE).unwrap();
    bench.start = pattern();
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            if empty.contains(x, y) {
                bench.start.set_pixel(x, y, [255, 255, 255, 0]);
            }
        }
    }
    bench.start.save(&bench.root.join(SAVE)).unwrap();
    bench.h.key(Key::F5, Modifiers::NONE);
    bench.rest(2);
    bench.untouched("the file");
    bench.mark(PixelBox::new([15, 12], [20, 20]));
    // Something to redo.
    let other = PixelBox::new([0, 0], [3, 3]);
    bench.mark(other);
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.command(Key::Z);
    assert!(!bench.h.unsaved());
    bench.mark(PixelBox::new([15, 12], [20, 20]));
    bench.h.key(Key::ArrowRight, Modifiers::NONE);
    assert!(bench.h.editor.shown_image("um").unwrap() != &bench.start);
    bench.h.key(Key::Enter, Modifiers::NONE);
    bench.rest(2);
    assert_eq!(bench.piece(), None);
    bench.untouched("landed");
    assert!(!bench.h.unsaved());
    bench.shows_image(&bench.start, "landed");
    assert_eq!(bench.marked(), Some(PixelBox::new([16, 12], [21, 20])));
    bench.command(Key::Y);
    assert_eq!(bench.image().pixel(2, 2), [0; 4], "the redo is still there");
}

#[test]
fn four_turns_bring_it_back_and_a_mirror_keeps_its_place() {
    for (marked, at) in [
        ([[10, 10], [14, 12]], [30, 20]),
        ([[10, 10], [13, 12]], [30, 20]),
        ([[10, 10], [11, 16]], [30, 20]),
        ([[0, 5], [50, 5]], [5, 5]),
        ([[0, 5], [50, 8]], [63, 47]),
        ([[0, 5], [50, 8]], [-50, -3]),
        ([[3, 0], [3, 47]], [63, -47]),
    ] {
        let mut bench = Bench::lifting();
        bench.mark(PixelBox::new(marked[0], marked[1]));
        assert!(bench.h.editor.move_paint_piece(at));
        let start = bench.piece();
        bench.rest(1);
        let shown = bench.h.editor.shown_image("um").unwrap().clone();
        for flip in [Flip::Horizontal, Flip::Vertical] {
            bench.h.editor.flip_paint_piece(flip);
            assert_eq!(bench.piece(), start, "{marked:?} {flip:?}");
            bench.h.editor.flip_paint_piece(flip);
        }
        for turn in 1..=4 {
            bench.h.editor.turn_paint_piece();
            let (at, size, _) = bench.piece().unwrap();
            for axis in 0..2 {
                assert!(at[axis] < i64::from(SIZE[axis]), "{marked:?} {turn}");
                assert!(at[axis] + i64::from(size[axis]) > 0, "{marked:?} {turn}");
            }
        }
        assert_eq!(bench.piece(), start, "{marked:?}");
        bench.floats(&shown, "four turns");
    }
}

#[test]
fn one_pixel_of_it_stays_on_the_image_and_what_is_past_the_edge_is_lost() {
    for (to, at, around) in [
        ([900, 900], [63, 47], [[63, 47], [63, 47]]),
        ([-900, 3], [-29, 3], [[0, 3], [0, 27]]),
        ([i64::MIN, i64::MAX], [-29, 47], [[0, 47], [0, 47]]),
    ] {
        for lifted in [true, false] {
            let mut bench = Bench::lifting();
            let piece = copied(&bench.start);
            let born = if lifted {
                bench.h.editor.move_paint_piece(to)
            } else {
                bench.h.editor.paste_paint_piece(piece.clone(), to)
            };
            assert!(born);
            assert_eq!(bench.piece(), Some((at, [30, 25], lifted)));
            let around = PixelBox::new(around[0], around[1]);
            assert_eq!(bench.marked(), Some(around));
            let shown = laid(&bench.start, &piece, at, lifted);
            bench.floats(&shown, "past the edge");
            // Nothing is lost before it lands.
            bench.h.editor.move_paint_piece([12, 9]);
            let whole = laid(&bench.start, &piece, [12, 9], lifted);
            bench.floats(&whole, "brought back");
            bench.h.editor.move_paint_piece(to);
            bench.h.editor.land_paint_piece();
            assert_image!(bench.image(), &shown);
            assert_eq!(bench.marked(), Some(around));
        }
    }
}

#[test]
fn giving_up_brings_the_area_of_before_back() {
    let mut bench = Bench::floating();
    assert!(bench.h.editor.give_up_paint_piece());
    bench.back("lifted");
    assert!(!bench.h.editor.give_up_paint_piece(), "there is none");
    assert!(!bench.h.editor.land_paint_piece(), "there is none");
    let piece = copied(&bench.start);
    assert!(bench.h.editor.paste_paint_piece(piece.clone(), [1, 1]));
    bench.rest(1);
    bench.h.editor.give_up_paint_piece();
    bench.back("pasted");
    bench.h.editor.drop_paint_area();
    assert!(bench.h.editor.paste_paint_piece(piece, [1, 1]));
    bench.rest(1);
    bench.h.editor.give_up_paint_piece();
    bench.goes("pasted with no area");
    bench.untouched("pasted with no area");
}

#[test]
fn row_06_ctrl_z_gives_the_piece_up_and_undoes_nothing_else() {
    for by_button in [false, true] {
        let mut bench = Bench::lifting();
        bench.h.editor.erase_paint_area(ERASE_STEP);
        bench.rest(1);
        let erased = bench.image().clone();
        bench.mark(PixelBox::new([0, 0], [20, 20]));
        bench.h.editor.move_paint_piece([40, 20]);
        bench.rest(1);
        if by_button {
            bench.click("Desfazer");
        } else {
            let before =
                std::mem::replace(&mut bench.h.modifiers, Modifiers::COMMAND | Modifiers::CTRL);
            // The key held: the presses Windows repeats come as presses.
            for _ in 0..4 {
                let press = bench.h.key_event(Key::Z, true);
                bench.h.frame(vec![press]);
            }
            let release = bench.h.key_event(Key::Z, false);
            bench.h.frame(vec![release]);
            bench.h.modifiers = before;
        }
        bench.rest(1);
        assert_eq!(bench.piece(), None);
        assert_image!(bench.image(), &erased);
        bench.shows_image(&erased, "given up");
        assert_eq!(bench.h.steps(), (1, false));
        assert_eq!(bench.marked(), Some(PixelBox::new([0, 0], [20, 20])));
        bench.command(Key::Z);
        bench.untouched("the next press");
    }
    // With nothing in the undo the button is there for the piece.
    let mut bench = Bench::floating();
    bench.click("Desfazer");
    bench.back("the button");
}

#[test]
fn row_07_ctrl_y_leaves_the_piece_floating() {
    let mut bench = Bench::lifting();
    bench.h.editor.erase_paint_area(ERASE_STEP);
    bench.rest(1);
    bench.command(Key::Z);
    bench.untouched("undone");
    bench.h.editor.move_paint_piece(TO);
    bench.command(Key::Y);
    let moved = bench.moved();
    bench.floats(&moved, "Ctrl+Y");
    bench.command(Key::Z);
    bench.back("Ctrl+Z");
    bench.command(Key::Y);
    assert!(bench.image() != &bench.start, "the redo is still there");
}

#[test]
fn row_12_delete_throws_the_piece_away_and_leaves_the_hole() {
    let mut bench = Bench::floating();
    let mut hole = bench.start.clone();
    hole.fill_mask(&area().mask(SIZE).unwrap(), [0; 4]).unwrap();
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.rest(1);
    assert!(bench.h.editor.scene().entity("Caixa").is_some());
    assert_eq!(bench.piece(), None);
    assert_image!(bench.image(), &hole);
    bench.shows_image(&hole, "lifted");
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.h.undo_label(), Some(ERASE_STEP));
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
    // A pasted one just goes.
    let mut bench = Bench::lifting();
    let piece = copied(&bench.start);
    bench.h.editor.paste_paint_piece(piece, TO);
    bench.rest(1);
    bench.h.key(Key::Delete, Modifiers::NONE);
    bench.rest(1);
    assert_eq!(bench.piece(), None);
    bench.untouched("pasted");
    bench.shows_image(&bench.start, "pasted");
    assert_eq!(bench.marked(), Some(bench.landed_area()));
}

#[test]
fn row_11_a_paste_lands_the_one_that_floated() {
    let mut bench = Bench::floating();
    let (piece, moved) = (copied(&bench.start), bench.moved());
    assert!(bench.h.editor.paste_paint_piece(piece.clone(), [2, 30]));
    bench.rest(1);
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.piece(), Some(([2, 30], [30, 25], false)));
    let both = laid(&moved, &piece, [2, 30], false);
    bench.shows_image(&both, "both");
    bench.h.editor.give_up_paint_piece();
    bench.rest(1);
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    bench.shows_image(&moved, "the first one stays");
}

#[test]
fn rows_15_and_16_looking_around_keeps_it_floating() {
    let mut bench = Bench::floating();
    let moved = bench.moved();
    let canvas = bench.h.control(panel::CANVAS).unwrap();
    bench.h.editor.studio.view.step(canvas, SIZE, true);
    bench.floats(&moved, "the zoom");
    bench.h.editor.studio.view.fit();
    bench.h.editor.studio.show_uv = false;
    bench.floats(&moved, "Ilhas UV");
    let faces = bench.faces();
    bench.h.editor.select_mesh_faces(faces[..1].to_vec());
    bench.h.editor.studio.options.face_lock = true;
    bench.floats(&moved, "the faces");
    // The dropper reads what the screen shows: the piece, and its hole.
    for pixel in [[21, 15], [13, 10], [2, 2]] {
        let at = bench.at(pixel);
        bench.h.modifiers = Modifiers::ALT;
        bench.click_at(at);
        bench.h.modifiers = Modifiers::NONE;
        let [x, y] = pixel.map(|at| at as u32);
        assert_eq!(bench.h.editor.qa_brush_color(), moved.pixel(x, y));
    }
    bench.floats(&moved, "Alt+click");
    // The lock of the faces holds no piece: it is the whole rectangle.
    bench.h.editor.land_paint_piece();
    assert_image!(bench.image(), &moved);
}

#[test]
fn row_01_another_tool_lands_it_before_it_paints() {
    for tool in [PaintTool::Brush, PaintTool::Select, PaintTool::Sample] {
        let mut bench = Bench::floating();
        let moved = bench.moved();
        bench.h.editor.studio.tool = tool;
        bench.rest(2);
        assert_eq!(bench.piece(), None, "{tool:?}");
        assert_image!(bench.image(), &moved, "{tool:?}");
        bench.shows_image(&moved, "another tool");
        assert_eq!(bench.h.steps(), (1, false), "{tool:?}");
        assert_eq!(bench.marked(), Some(bench.landed_area()));
    }
    // With the tool chosen and the press in one frame the paint goes over the landed pixels.
    let mut bench = Bench::floating();
    let at = bench.at([22, 16]);
    bench.move_at(at);
    bench.h.editor.studio.tool = PaintTool::Brush;
    let press = bench.h.button(at, true);
    bench.h.frame(vec![press]);
    bench.release_at(at);
    assert_eq!(bench.image().pixel(22, 16), COLOR);
    assert_eq!(bench.h.steps(), (2, false));
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.moved());
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
}

#[test]
fn row_18_ctrl_a_lands_it() {
    let mut bench = Bench::only_lands("Ctrl+A", Bench::floating(), |b| b.command(Key::A));
    assert_eq!(bench.marked(), Some(PixelBox::image(SIZE)));
    let moved = bench.moved();
    bench.rest(1);
    bench.shows_image(&moved, "Ctrl+A");
}

#[test]
fn row_19_the_other_tabs_of_the_studio_land_it() {
    for (what, tab) in [
        ("Modelagem", StudioTab::Model),
        ("UV", StudioTab::Uv),
        ("Animação", StudioTab::Animation),
    ] {
        let mut bench = Bench::floating();
        let moved = bench.moved();
        bench.h.editor.studio.tab = tab;
        bench.rest(1);
        assert_eq!(bench.piece(), None, "{what}");
        assert_image!(bench.image(), &moved, "{what}");
        bench.rest(2);
        bench.draws_image(&moved, what);
        assert_eq!(bench.h.steps(), (1, false), "{what}");
        assert_eq!(bench.marked(), Some(bench.landed_area()), "{what}");
    }
    // By its button, in the frame of the click.
    let mut bench = Bench::floating();
    bench.click_text("Modelagem");
    assert_eq!(bench.h.editor.studio.tab, StudioTab::Model);
    assert_image!(bench.image(), &bench.moved());
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn rows_21_and_22_the_other_modes_and_a_test_land_it() {
    let changes: [(&str, Change); 3] = [
        ("Cena", |b| b.h.editor.set_tab(Tab::Scene)),
        ("a test", |b| {
            let scene = b.h.editor.scene_id.clone();
            b.h.editor.start_with(&scene, Driver::Person).unwrap();
        }),
        ("an agent's test", |b| {
            let scene = b.h.editor.scene_id.clone();
            b.h.editor.start_with(&scene, Driver::Agent).unwrap();
        }),
    ];
    for (what, change) in changes {
        let mut bench = Bench::only_lands(what, Bench::floating(), change);
        let moved = bench.moved();
        bench.draws_image(&moved, what);
        assert_eq!(bench.marked(), Some(bench.landed_area()), "{what}");
        // A landed image was never saved: it does not leave the memory.
        bench.h.editor.state.images.evict_clean();
        assert_image!(bench.image(), &moved, "{what}");
    }
}

/// Ações de entrada and Variáveis do jogo edit the project from inside the Pintura: the piece
/// lands as they open, so Ctrl+Z undoes what the dialog changed first, and then the move.
#[test]
fn the_dialogs_of_the_projeto_menu_land_it_before_their_own_steps() {
    let dialogs: [(Change, [&str; 3]); 2] = [
        (
            |b| {
                b.click_text("Projeto");
                b.click_text("Ações de entrada…");
            },
            ["Nome da nova ação", "Criar ação", "Fechar ações de entrada"],
        ),
        (
            |b| {
                b.click_text("Projeto");
                b.click_text("Variáveis do jogo…");
            },
            [
                "Nome da nova variável",
                "Criar variável",
                "Fechar variáveis do jogo",
            ],
        ),
    ];
    for (open, [hint, create, close]) in dialogs {
        let mut bench = Bench::only_lands(create, Bench::floating(), open);
        let moved = bench.moved();
        let project = bench.h.editor.state.project.clone();
        bench.click_text(hint);
        bench.h.frame(vec![Event::Text("Pontos".into())]);
        bench.click_text(create);
        let at = bench.h.control(close).expect(close).center();
        bench.click_at(at);
        bench.rest(20);
        assert_ne!(bench.h.editor.state.project, project, "{create}");
        assert_eq!(bench.h.steps(), (2, false), "{create}");
        bench.command(Key::Z);
        bench.rest(2);
        assert_eq!(bench.h.editor.state.project, project, "{create}");
        assert_image!(bench.image(), &moved, "{create}");
        assert_eq!(bench.h.undo_label(), Some(MOVE_STEP), "{create}");
        bench.command(Key::Z);
        bench.rest(2);
        assert_image!(bench.image(), &bench.start, "{create}");
    }
}

#[test]
fn row_23_another_scene_lands_it() {
    let bench = Bench::only_lands("another scene", Bench::floating(), |b| {
        let scene = b.h.editor.state.project.scenes[1].id.clone();
        b.h.show_scene(scene);
    });
    bench.draws_image(&bench.moved(), "another scene");
    assert_eq!(bench.marked(), None);
}

#[test]
fn rows_24_and_26_another_piece_lands_it_on_the_texture_where_it_was() {
    let shared = |project: &mut Project| {
        let other = project.scenes[0].entity_mut("Outra").unwrap();
        other.material.texture = Some("um".into());
    };
    let floating = || {
        let mut bench = Bench::with(shared);
        bench.start = glass();
        *bench.h.editor.state.images.get_mut("um").unwrap() = glass();
        bench.h.editor.refresh_texture("um");
        bench.h.editor.studio.shared_edit = Some("um".into());
        bench.h.editor.studio.tool = PaintTool::Area;
        bench.rest(1);
        bench.mark(area());
        bench.h.editor.move_paint_piece(TO);
        bench.rest(1);
        bench
    };
    let mut bench = floating();
    let (moved, steps) = (bench.moved(), bench.h.steps().0);
    bench.h.editor.select(Some("Outra".into()));
    bench.rest(2);
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.h.steps(), (steps + 1, false));
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
    assert_eq!(bench.marked(), Some(bench.landed_area()), "row 24");
    let others: [(&str, Change); 3] = [
        ("another texture", |b| {
            b.h.editor.select(Some("Outra".into()));
        }),
        ("nothing selected", |b| b.h.editor.select(None)),
        ("no texture", |b| {
            let piece = b.h.editor.scene_mut().entity_mut("Caixa").unwrap();
            piece.material.texture = None;
        }),
    ];
    for (what, change) in others {
        let mut bench = Bench::floating();
        let moved = bench.moved();
        change(&mut bench);
        bench.rest(2);
        assert_eq!(bench.piece(), None, "{what}");
        assert_image!(bench.image(), &moved, "{what}");
        let other = bench.h.editor.state.images.get("dois");
        assert!(other.is_none_or(|other| other == &pattern()), "{what}");
        bench.draws_image(&moved, what);
        assert_eq!(bench.h.undo_label(), Some(MOVE_STEP), "{what}");
        assert_eq!(bench.marked(), None, "{what}");
    }
}

#[test]
fn row_25_a_shared_texture_that_waits_lifts_pastes_and_erases_nothing() {
    let mut bench = shared();
    bench.h.editor.select(Some("Outra".into()));
    bench.h.editor.studio.tool = PaintTool::Area;
    bench.rest(2);
    assert!(bench.h.shows("Pintura pausada"));
    let piece = copied(&bench.start);
    assert!(!bench.h.editor.lift_paint_piece());
    assert!(!bench.h.editor.move_paint_piece(TO));
    assert!(!bench.h.editor.paste_paint_piece(piece, TO));
    assert_eq!(bench.piece(), None);
    bench.untouched("it waits");
    // Another piece that begins to use the texture with the pixels in the air: they stay
    // there, and Delete waits too.
    let mut bench = Bench::floating();
    let other = bench.h.editor.scene_mut().entity_mut("Outra").unwrap();
    other.material.texture = Some("um".into());
    bench.rest(1);
    assert!(bench.h.editor.shared_texture_waits("um"));
    let steps = bench.h.steps();
    bench.h.key(Key::Delete, Modifiers::NONE);
    assert!(bench.piece().is_some());
    assert_image!(bench.image(), &bench.start);
    assert_eq!(bench.h.steps(), steps);
}

#[test]
fn nothing_is_lifted_out_of_selecionar_area_or_without_an_area() {
    let mut bench = Bench::lifting();
    bench.h.editor.drop_paint_area();
    assert!(!bench.h.editor.lift_paint_piece(), "no area");
    bench.mark(area());
    let piece = copied(&bench.start);
    let places: [(&str, Change); 3] = [
        ("another tool", |b| {
            b.h.editor.studio.tool = PaintTool::Brush
        }),
        ("another tab", |b| b.h.editor.studio.tab = StudioTab::Uv),
        ("another mode", |b| b.h.editor.set_tab(Tab::Scene)),
    ];
    for (what, change) in places {
        change(&mut bench);
        bench.rest(1);
        assert!(!bench.h.editor.lift_paint_piece(), "{what}");
        assert!(!bench.h.editor.turn_paint_piece(), "{what}");
        let pasted = bench.h.editor.paste_paint_piece(piece.clone(), TO);
        assert!(!pasted, "{what}");
        assert_eq!(bench.piece(), None);
        bench.untouched(what);
    }
}

#[test]
fn rows_27_and_28_tamanho_da_textura_lands_it_first() {
    let mut bench = Bench::only_lands("the dialog", Bench::floating(), |b| {
        b.h.editor.open_texture_size();
        assert!(b.h.editor.studio.resize.is_some());
    });
    let moved = bench.moved();
    bench.shows_image(&moved, "the dialog");
    bench.click_text("Cancelar");
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    resize(&mut bench);
    bench.goes("another size");
    let small = bench.image().clone();
    bench.shows_image(&small, "another size");
    bench.command(Key::Z);
    assert_image!(bench.image(), &moved);
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
}

#[test]
fn row_29_whatever_gives_the_piece_another_image_lands_it_first() {
    fn sources(b: &Bench) -> [(PathBuf, AssetKind); 1] {
        let file = b.root.join("fora.png");
        pattern().save(&file).unwrap();
        [(file, AssetKind::Texture)]
    }
    let changes: [(&str, bool, Change); 4] = [
        ("a new texture", false, |b| b.h.editor.create_texture(256)),
        ("an independent copy", true, |b| {
            b.h.editor.copy_texture("um");
        }),
        ("the copy of the Properties", true, |b| {
            b.h.editor.copy_texture_asset("um").unwrap();
        }),
        ("an import, or a replacement", false, |b| {
            let sources = sources(b);
            assert_eq!(b.h.editor.import_files(&sources, "", true).len(), 1);
        }),
    ];
    for (what, copies, change) in changes {
        let mut bench = Bench::lands(what, Bench::floating(), change);
        let moved = bench.moved();
        if copies {
            // The copy has what the person saw.
            let project = &bench.h.editor.state.project;
            let copy = project.assets.last().unwrap().id.clone();
            assert!(copy != "um" && copy != "dois");
            let image = bench.h.editor.state.images.get(&copy).unwrap();
            assert_image!(image, &moved, "{what}");
        }
        // The landing is a step of its own, under the one of the change.
        while bench.h.undo_label().is_some_and(|step| step != MOVE_STEP) {
            bench.command(Key::Z);
            assert_image!(bench.image(), &moved, "{what}");
        }
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start, "{what}");
    }
    // Remover textura, in the Textura menu: a landing in the middle of a click, which goes on.
    let mut bench = Bench::floating();
    let moved = bench.moved();
    bench.click("Textura");
    bench.click_text("Remover textura");
    let piece = bench.h.editor.scene().entity("Caixa").unwrap();
    assert_eq!(piece.material.texture, None);
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.h.steps(), (2, false));
    bench.goes("no texture");
    bench.command(Key::Z);
    let piece = bench.h.editor.scene().entity("Caixa").unwrap();
    assert_eq!(piece.material.texture.as_deref(), Some("um"));
    assert_image!(bench.image(), &moved);
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
    // An image imported beside it leaves it floating.
    let mut bench = Bench::floating();
    let outside = sources(&bench);
    bench.h.editor.import_files(&outside, "", false);
    bench.rest(2);
    assert!(bench.piece().is_some());
    assert_image!(bench.image(), &bench.start);
    let moved = bench.moved();
    bench.shows_image(&moved, "an import to the Library");
}

#[test]
fn row_30_the_exported_png_is_what_the_screen_showed() {
    let mut bench = Bench::floating();
    let moved = bench.moved();
    let image = bench.h.editor.image_to_export("um").unwrap();
    assert_image!(image, &moved);
    bench.rest(2);
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.marked(), Some(bench.landed_area()));
}

#[test]
fn row_31_every_save_lands_it_and_writes_it() {
    let saves: [(&str, Change); 3] = [
        ("Ctrl+S", |b| b.command(Key::S)),
        ("the menu", |b| assert!(b.h.editor.save())),
        ("an agent's save", |b| {
            assert!(b.h.editor.save_from("Agente: "));
        }),
    ];
    for (what, save) in saves {
        let mut bench = Bench::only_lands(what, Bench::floating(), save);
        let moved = bench.moved();
        let file = bench.root.join(SAVE);
        assert_image!(PaintImage::load(&file).unwrap(), moved, "{what}");
        assert!(!bench.h.unsaved(), "{what}");
        assert!(!bench.h.editor.state.images.has_dirty(), "{what}");
        assert_eq!(bench.marked(), Some(bench.landed_area()), "{what}");
        // The file is what is drawn from now on: no pixels are left in its place.
        let editor = &bench.h.editor;
        assert_eq!(editor.renderer.texture_override("um"), None, "{what}");
        let interface = &editor.play.game_ui;
        assert_eq!(interface.texture_override("um"), None, "{what}");
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start, "{what}");
        bench.shows_image(&bench.start, what);
        assert!(bench.h.unsaved(), "{what}");
    }
    // Past the edge: what is on the image is written.
    let mut bench = Bench::floating();
    bench.h.editor.move_paint_piece([50, 40]);
    assert!(bench.h.editor.save());
    let expected = laid(&bench.start, &copied(&bench.start), [50, 40], true);
    assert_image!(bench.image(), &expected);
    let file = bench.root.join(SAVE);
    assert_image!(PaintImage::load(&file).unwrap(), expected);
    assert_eq!(bench.marked(), Some(PixelBox::new([50, 40], [63, 47])));
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
    assert!(!bench.h.unsaved());
}

#[test]
fn row_32_leaving_the_project_lands_it_before_the_question() {
    let leaves: [(&str, Change); 2] = [
        ("Início", |b| b.h.go_home()),
        ("the window", |b| {
            b.h.close = true;
            b.rest(1);
            b.h.close = false;
        }),
    ];
    for (what, leave) in leaves {
        let bench = Bench::only_lands(what, Bench::floating(), leave);
        assert!(bench.h.asks_to_save(), "{what}");
        assert!(!bench.h.closes(), "{what}");
    }
    // Pixels back in their place are nothing to save.
    let mut bench = Bench::lifting();
    bench.h.editor.lift_paint_piece();
    bench.h.close = true;
    bench.rest(1);
    assert!(bench.h.closes());
}

#[test]
fn row_33_an_agent_that_changes_the_pixels_gives_it_up() {
    let paint = json!([{"op": "paint", "entity": "Caixa", "steps": [
        {"type": "rect", "from": [0, 0], "to": [5, 5], "color": "#C81E3C"}
    ]}]);
    let mut bench = Bench::floating();
    bench.agent_apply(paint.clone());
    assert_eq!(bench.piece(), None);
    bench.rest(2);
    let painted = bench.image().clone();
    let mut expected = bench.start.clone();
    let corner = PixelBox::new([0, 0], [5, 5]).mask(SIZE).unwrap();
    expected.fill_mask(&corner, COLOR).unwrap();
    assert_image!(painted, expected);
    bench.shows_image(&painted, "an agent's painting");
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.console(AGENT_CHANGED), 1);
    bench.stays("an agent's painting");
    // Its undo and its redo too, and each tells it once.
    for (told, method) in [(2, "undo"), (3, "redo")] {
        bench.h.editor.move_paint_piece(TO);
        bench.rest(1);
        bench.h.agent(method, json!({})).unwrap();
        assert_eq!(bench.piece(), None, "{method}");
        bench.rest(2);
        let image = bench.image().clone();
        bench.shows_image(&image, method);
        assert_eq!(bench.console(AGENT_CHANGED), told, "{method}");
        bench.stays(method);
    }
    // Another size drops the area as well.
    bench.h.editor.move_paint_piece(TO);
    bench.agent_apply(json!([
        {"op": "texture", "entity": "Caixa", "edit": {"type": "resize", "size": [32, 24]}}
    ]));
    assert_eq!(bench.piece(), None);
    assert_eq!(bench.console(AGENT_CHANGED), 4);
    bench.goes("an agent's size");
    let image = bench.image().clone();
    bench.shows_image(&image, "an agent's size");
    // A batch that fails changes nothing.
    let mut bench = Bench::floating();
    let mut fails = paint.as_array().unwrap().clone();
    fails.push(json!({"op": "delete_entities", "ids": ["Nenhuma"]}));
    let refused = bench.h.agent("apply", json!({ "commands": fails }));
    assert!(refused.is_err());
    let moved = bench.moved();
    bench.floats(&moved, "a batch that failed");
}

#[test]
fn row_34_an_agent_that_works_elsewhere_leaves_it_floating() {
    let mut bench = Bench::floating();
    let moved = bench.moved();
    bench.agent_apply(json!([{"op": "rename_project", "name": "Do agente"}]));
    bench.agent_apply(json!([{"op": "paint", "entity": "Outra", "steps": [
        {"type": "fill", "at": [0, 0], "color": "#000000"}
    ]}]));
    bench.h.agent("undo", json!({})).unwrap();
    bench.agent_apply(json!([{"op": "delete_entities", "ids": ["Outra"]}]));
    bench.rest(2);
    assert_eq!(bench.piece(), Some((TO, [30, 25], true)));
    assert_image!(bench.image(), &bench.start);
    assert!(!bench.h.editor.state.images.is_dirty("um"));
    bench.shows_image(&moved, "elsewhere");
    let steps = bench.h.steps().0;
    bench.h.editor.land_paint_piece();
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.h.steps(), (steps + 1, false));
}

#[test]
fn row_35_an_agent_that_selects_or_deletes_the_piece_lands_it() {
    let mut bench = Bench::floating();
    let moved = bench.moved();
    let other = json!({ "ids": ["Outra"] });
    bench.h.agent("select", other).unwrap();
    // Before its next request, in the same frame.
    assert_eq!(bench.piece(), None);
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
    bench.goes("another texture");
    // A step of the person's, never inside the agent's.
    let mut bench = Bench::floating();
    bench.agent_apply(json!([{"op": "delete_entities", "ids": ["Caixa"]}]));
    assert_eq!(bench.piece(), None);
    bench.rest(1);
    assert_image!(bench.image(), &moved);
    bench.draws_image(&moved, "the object deleted");
    assert_eq!(bench.h.steps(), (2, false));
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
    assert!(bench.h.editor.scene().entity("Caixa").is_none());
    bench.command(Key::Z);
    assert!(bench.h.editor.scene().entity("Caixa").is_some());
    // The scene it is in, too.
    let mut bench = Bench::floating();
    let scene = bench.h.editor.scene_id.clone();
    bench.agent_apply(json!([
        {"op": "set_start_scene", "scene": bench.h.editor.state.project.scenes[1].id},
        {"op": "delete_scene", "scene": scene}
    ]));
    bench.rest(1);
    assert_eq!(bench.piece(), None);
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
}

#[test]
fn row_36_a_texture_that_leaves_the_project_takes_the_piece_with_it() {
    let mut bench = Bench::floating();
    let assets = &mut bench.h.editor.state.project.assets;
    assets.retain(|asset| asset.id != "um");
    bench.h.editor.follow_paint_area();
    assert_eq!(bench.piece(), None);
    assert_eq!(bench.marked(), None);
    assert_eq!(bench.console(TEXTURE_GONE), 1);
    assert_image!(bench.image(), &bench.start);
    // By an agent's batch, with its file.
    let mut bench = Bench::floating();
    bench.agent_apply(json!([
        {"op": "update_entity", "entity": "Caixa", "patch": {"material": {"texture": null}}},
        {"op": "delete_asset", "asset": "um"}
    ]));
    assert!(bench.h.editor.state.project.asset("um").is_none());
    assert_eq!(bench.piece(), None);
    bench.rest(2);
    assert_eq!(bench.console(TEXTURE_GONE), 1);
    assert_eq!(bench.console(AGENT_CHANGED), 0);
    assert_eq!(bench.marked(), None);
    let editor = &bench.h.editor;
    assert_eq!(editor.renderer.texture_override("um"), None);
    assert_eq!(editor.play.game_ui.texture_override("um"), None);
    assert_eq!(bench.h.steps(), (1, false), "the agent's alone");
}

#[test]
fn rows_37_and_38_an_agent_reads_the_document_without_the_piece() {
    let read = |bench: &mut Bench| {
        [
            ("studio", json!({"what": "texture", "entity": "Caixa"})),
            ("document", json!({"textures": "dirty"})),
            ("status", json!({})),
        ]
        .map(|(method, params)| bench.h.agent(method, params).unwrap())
    };
    let mut bench = Bench::lifting();
    let without = read(&mut bench);
    bench.h.editor.move_paint_piece(TO);
    bench.rest(1);
    let with = read(&mut bench);
    assert!(without == with, "{without:?} {with:?}");
    // There is no picture to read without a GPU; asking for one is what counts here.
    let _ = bench.h.agent("screenshot", json!({}));
    let moved = bench.moved();
    bench.floats(&moved, "an agent that looks");
}

#[test]
fn a_window_that_loses_the_focus_keeps_it_floating() {
    let mut bench = Bench::floating();
    let moved = bench.moved();
    bench.h.focused = false;
    bench.h.frame(vec![Event::WindowFocused(false)]);
    bench.floats(&moved, "without the focus");
    bench.h.focused = true;
    bench.h.frame(vec![Event::WindowFocused(true)]);
    bench.floats(&moved, "with it again");
}

#[test]
fn a_file_changed_outside_gives_it_up() {
    let mut bench = Bench::floating();
    let outside = PaintImage::new(SIZE[0], SIZE[1], [9, 9, 9, 255]).unwrap();
    outside.save(&bench.root.join(SAVE)).unwrap();
    bench.h.key(Key::F5, Modifiers::NONE);
    bench.rest(2);
    assert_eq!(bench.piece(), None);
    assert_image!(bench.image(), &outside);
    bench.shows_image(&outside, "another file");
    assert_eq!(bench.console(FILE_CHANGED), 1);
    assert_eq!(bench.h.steps(), (0, false));
    bench.stays("the same size");
    // The same pixels written again are the same image: it floats on, and it lands.
    let mut bench = Bench::floating();
    let file = bench.root.join(SAVE);
    let same = bench.start.clone();
    std::fs::remove_file(&file).unwrap();
    same.save(&file).unwrap();
    bench.h.key(Key::F5, Modifiers::NONE);
    let moved = bench.moved();
    bench.floats(&moved, "the same pixels");
    assert_eq!(bench.console(FILE_CHANGED), 0);
    assert!(bench.h.editor.land_paint_piece());
    assert_image!(bench.image(), &moved);
}

#[test]
fn a_file_changed_outside_is_never_written_over_by_the_piece() {
    let outside = PaintImage::new(SIZE[0], SIZE[1], [9, 9, 9, 255]).unwrap();
    let leaves: [(&str, Change); 7] = [
        ("Ctrl+S", |b| b.command(Key::S)),
        ("the menu", |b| assert!(b.h.editor.save())),
        ("an agent's save", |b| {
            assert!(b.h.editor.save_from("Agente: "));
        }),
        ("a test", |b| {
            let scene = b.h.editor.scene_id.clone();
            b.h.editor.start_with(&scene, Driver::Agent).unwrap();
            b.h.stop_test();
        }),
        ("Exportar jogo", |b| b.h.open_export()),
        ("the window", |b| {
            b.h.close = true;
            b.rest(1);
            assert!(b.h.closes() && !b.h.asks_to_save());
        }),
        // With the button that moves it still held.
        ("Ctrl+S in a move", |b| {
            b.hold([25, 20], [30, 30]);
            assert!(b.dragging());
            b.command(Key::S);
            assert!(!b.dragging());
            let at = b.at([30, 30]);
            b.release_at(at);
        }),
    ];
    for (what, leave) in leaves {
        // The editor has the focus all along: nothing else looks at the files.
        let mut bench = Bench::floating();
        let file = bench.root.join(SAVE);
        outside.save(&file).unwrap();
        leave(&mut bench);
        assert_eq!(bench.piece(), None, "{what}");
        assert_image!(bench.image(), &outside, "{what}");
        assert!(bench.h.editor.save(), "{what}");
        assert_image!(PaintImage::load(&file).unwrap(), outside, "{what}");
        assert_eq!(bench.console(FILE_CHANGED), 1, "{what}");
        assert_eq!(bench.h.steps(), (0, false), "{what}");
    }
}

#[test]
fn an_agent_that_imports_the_file_of_the_texture_gives_it_up() {
    let mut bench = Bench::lifting();
    // Painted and not saved: the file has other pixels.
    let image = bench.h.editor.state.images.get_mut("um").unwrap();
    image.set_pixel(0, 0, COLOR);
    bench.h.editor.refresh_texture("um");
    bench.h.editor.move_paint_piece(TO);
    bench.rest(1);
    assert!(bench.piece().is_some());
    let asked = json!({ "path": bench.root.join(SAVE) });
    bench.h.agent("import", asked).unwrap();
    assert_eq!(bench.piece(), None);
    bench.rest(2);
    assert_image!(bench.image(), &bench.start);
    bench.shows_image(&bench.start, "the file");
    assert_eq!(bench.console(AGENT_CHANGED), 1);
    assert_eq!(bench.console(FILE_CHANGED), 0);
}

#[test]
fn another_file_for_the_texture_gives_it_up() {
    let mut bench = Bench::floating();
    pattern()
        .save(&bench.root.join("Imagens/nova.png"))
        .unwrap();
    bench.h.relink("um", "Imagens/nova.png");
    assert_eq!(bench.piece(), None);
    bench.rest(2);
    assert_image!(bench.image(), &pattern());
    assert_eq!(bench.console(FILE_CHANGED), 1);
    bench.goes("another image");
    let sent = bench.h.editor.renderer.texture_override("um");
    assert!(sent.is_none_or(|sent| sent == &pattern().pixels[..]));
}

#[test]
fn it_never_lands_over_pixels_it_was_not_lifted_from() {
    let mut bench = Bench::floating();
    let image = bench.h.editor.state.images.get_mut("um").unwrap();
    image.set_pixel(0, 0, COLOR);
    let changed = image.clone();
    // The screen is never given the old pixels, whoever asks before the piece is looked at.
    bench.h.editor.refresh_texture("um");
    bench.draws_image(&changed, "before the landing");
    assert!(!bench.h.editor.land_paint_piece());
    assert_eq!(bench.piece(), None);
    assert_image!(bench.image(), &changed);
    assert_eq!(bench.console(FILE_CHANGED), 1);
    bench.rest(2);
    bench.shows_image(&changed, "after it");
}

#[test]
fn exporting_the_game_lands_it() {
    let bench = Bench::floating();
    Bench::only_lands("Exportar jogo", bench, |b| b.h.open_export());
}

#[test]
fn an_edit_of_the_objects_that_reads_the_image_lands_it_first() {
    let changes: [(&str, Change); 3] = [
        ("Unir peças", |b| {
            let ids = ["Caixa", "Outra"].map(Id::from);
            b.h.editor.selection.ids = ids.to_vec();
            b.h.editor.join_pieces();
            assert!(b.h.editor.scene().entity("Outra").is_none());
        }),
        ("Separar em nova peça", |b| {
            let faces = b.faces();
            b.h.editor.select_mesh_faces(faces[..1].to_vec());
            b.h.editor.separate_faces();
            assert_eq!(b.h.editor.scene().entities.len(), 3);
        }),
        ("another texture of the Library", |b| {
            b.h.apply_texture("dois");
            let piece = b.h.editor.scene().entity("Caixa").unwrap();
            assert_eq!(piece.material.texture.as_deref(), Some("dois"));
        }),
    ];
    for (what, change) in changes {
        let mut bench = Bench::lands(what, Bench::floating(), change);
        // The landing is a step of its own, under the one of the edit.
        if bench.h.undo_label() != Some(MOVE_STEP) {
            bench.command(Key::Z);
        }
        assert_eq!(bench.h.undo_label(), Some(MOVE_STEP), "{what}");
        assert_image!(bench.image(), &bench.moved(), "{what}");
    }
}

#[test]
fn the_card_of_a_shape_lands_it_first() {
    // The parameters of the piece itself: with the card open nothing lands.
    let mut bench = Bench::floating();
    let moved = bench.moved();
    bench.h.editor.edit_primitive_parameters("Caixa");
    assert!(bench.h.shape_card());
    assert_eq!(bench.piece(), None);
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
    assert_eq!(bench.marked(), Some(bench.landed_area()));
    bench.h.close = true;
    bench.rest(1);
    assert!(bench.h.asks_to_save() && !bench.h.closes());
    // A new shape, given up: the pixels, the area and Delete are as after any landing.
    let mut bench = Bench::floating();
    bench.h.editor.create_primitive(Primitive::Cube, "Cubo");
    assert_eq!(bench.piece(), None);
    bench.rest(2);
    assert!(bench.h.shape_card());
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.rest(2);
    assert!(!bench.h.shape_card());
    assert_eq!(bench.h.editor.selected.as_deref(), Some("Caixa"));
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
    // Kept, it is the step over the landing.
    bench.h.editor.create_primitive(Primitive::Cube, "Cubo");
    bench.rest(2);
    bench.h.key(Key::Enter, Modifiers::NONE);
    bench.rest(2);
    assert!(!bench.h.shape_card());
    assert_eq!(bench.h.steps(), (2, false));
    assert_eq!(bench.h.undo_label(), Some("Criar forma paramétrica"));
    bench.command(Key::Z);
    assert_image!(bench.image(), &moved);
    assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
}

#[test]
fn an_edit_that_selects_another_object_is_the_step_over_the_landing() {
    let changes: [(&str, Change); 6] = [
        ("Ctrl+D", |b| b.command(Key::D)),
        ("Delete", |b| {
            b.click("Objeto: Caixa");
            assert!(b.piece().is_some());
            b.h.key(Key::Delete, Modifiers::NONE);
        }),
        ("Agrupar", |b| {
            let at = b.h.control("Objeto: Caixa").unwrap().center();
            b.move_at(at);
            for pressed in [true, false] {
                b.h.frame(vec![Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            b.rest(20);
            assert!(b.piece().is_some());
            b.click_text("Agrupar");
        }),
        ("Grupo vazio", |b| {
            b.click("+ Objeto");
            assert!(b.piece().is_some());
            b.click_text("Grupo vazio");
        }),
        ("Câmera", |b| {
            b.click("+ Objeto");
            b.click_text("Câmera");
        }),
        ("Colocar na cena", |b| {
            let scene = b.h.editor.scene_id.clone();
            let project = &mut b.h.editor.state.project;
            let model = project.save_model(&scene, "Outra", "Modelo").unwrap();
            b.h.place_model(&model);
        }),
    ];
    for (what, change) in changes {
        let mut bench = Bench::floating();
        let moved = bench.moved();
        let objects = |b: &Bench| b.h.editor.scene().entities.len();
        let before = objects(&bench);
        change(&mut bench);
        bench.rest(2);
        assert_eq!(bench.piece(), None, "{what}");
        assert_image!(bench.image(), &moved, "{what}");
        assert!(objects(&bench) != before, "{what}");
        assert_eq!(bench.h.steps(), (2, false), "{what}");
        bench.command(Key::Z);
        assert_eq!(objects(&bench), before, "{what}");
        assert_image!(bench.image(), &moved, "{what}: only the edit");
        assert_eq!(bench.h.undo_label(), Some(MOVE_STEP), "{what}");
    }
}
