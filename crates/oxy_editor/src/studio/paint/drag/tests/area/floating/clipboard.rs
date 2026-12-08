//! Copiar, Cortar and Colar, by the events of the window and by the buttons: what each takes and
//! leaves, where a paste goes, and who else has those keys.
use super::*;
use crate::studio::paint::{
    clipboard::{CLIPBOARD_TEXT, CUT_STEP},
    options,
};
use oxy_core::document::UiElement;

/// What egui-winit makes of the keys of the clipboard, with the release that follows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Clip {
    Copy,
    Cut,
    Paste,
}

impl Clip {
    fn event(self) -> Event {
        match self {
            Clip::Copy => Event::Copy,
            Clip::Cut => Event::Cut,
            // Any text does.
            Clip::Paste => Event::Paste("um texto de outro programa".into()),
        }
    }
    fn key(self) -> Key {
        match self {
            Clip::Copy => Key::C,
            Clip::Cut => Key::X,
            Clip::Paste => Key::V,
        }
    }
    fn button(self) -> &'static str {
        match self {
            Clip::Copy => options::COPY,
            Clip::Cut => options::CUT,
            Clip::Paste => options::PASTE,
        }
    }
}

impl Bench {
    fn clip(&mut self, clip: Clip) {
        self.clip_by(clip, false);
    }
    /// By the keys, or by its button.
    fn clip_by(&mut self, clip: Clip, button: bool) {
        if button {
            return self.click(clip.button());
        }
        self.h.modifiers = Modifiers::COMMAND | Modifiers::CTRL;
        self.h.frame(vec![clip.event()]);
        let up = self.h.key_event(clip.key(), false);
        self.h.modifiers = Modifiers::NONE;
        self.h.frame(vec![up]);
    }
    /// What was copied: its pixels and where they were.
    fn memory(&self) -> Option<(&PixelPiece, [i64; 2])> {
        let copied = self.h.editor.copied_pixels.as_ref()?;
        Some((&copied.piece, copied.at))
    }
    /// The image with the area transparent.
    fn hole(&self) -> PaintImage {
        let mut image = self.start.clone();
        let mask = area().mask(SIZE).unwrap();
        image.fill_mask(&mask, [0; 4]).unwrap();
        image
    }
    fn text_of(&mut self, id: &str) -> PaintImage {
        self.h.editor.state.images.get(id).unwrap().clone()
    }
}

#[test]
fn row_09_a_copy_changes_nothing_and_takes_the_piece_as_it_is() {
    for button in [false, true] {
        let mut bench = Bench::lifting();
        bench.clip_by(Clip::Copy, button);
        let expected = copied(&bench.start);
        assert!(bench.memory() == Some((&expected, [12, 9])));
        assert_eq!(bench.h.clipboard.as_deref(), Some(CLIPBOARD_TEXT));
        assert_eq!(bench.piece(), None);
        bench.untouched("an area at rest");
        bench.stays("an area at rest");
        // Moved, turned and mirrored, it goes on floating.
        let mut bench = Bench::floating();
        bench.h.editor.turn_paint_piece();
        bench.h.editor.flip_paint_piece(Flip::Vertical);
        let (at, size, _) = bench.piece().unwrap();
        let mut expected = copied(&bench.start);
        expected.turn(1);
        expected.flip(Flip::Vertical);
        bench.clip_by(Clip::Copy, button);
        assert!(bench.memory() == Some((&expected, at)));
        assert_eq!(bench.piece(), Some((at, size, true)));
        let shown = laid(&bench.start, &expected, at, true);
        bench.floats(&shown, "a copy of the piece");
        // Given up, the copy is still the turned one, where it was.
        bench.h.key(Key::Escape, Modifiers::NONE);
        bench.clip_by(Clip::Paste, button);
        assert_eq!(bench.piece(), Some((at, size, false)));
        let shown = laid(&bench.start, &expected, at, false);
        bench.floats(&shown, "the paste");
    }
}

#[test]
fn row_10_a_cut_without_a_piece_is_one_step() {
    for button in [false, true] {
        let mut bench = Bench::lifting();
        let faces = bench.faces();
        bench.h.editor.select_mesh_faces(faces[..1].to_vec());
        bench.h.editor.studio.options.face_lock = true;
        bench.rest(1);
        bench.clip_by(Clip::Cut, button);
        assert_image!(bench.image(), &bench.hole(), "the whole rectangle");
        assert_eq!(bench.h.steps(), (1, false));
        assert_eq!(bench.h.undo_label(), Some(CUT_STEP));
        assert_eq!(CUT_STEP, "Cortar pixels");
        assert!(bench.memory() == Some((&copied(&bench.start), [12, 9])));
        assert_eq!(bench.h.clipboard.as_deref(), Some(CLIPBOARD_TEXT));
        bench.stays("a cut");
        assert!(bench.h.editor.scene().entity("Caixa").is_some());
        // Back in its place every pixel that shows is the one of before.
        bench.clip_by(Clip::Paste, button);
        assert_eq!(bench.piece(), Some(([12, 9], [30, 25], false)));
        bench.h.key(Key::Enter, Modifiers::NONE);
        for (now, before) in (bench.image().pixels.chunks(4)).zip(bench.start.pixels.chunks(4)) {
            assert!(now == before || now[3] == 0 && before[3] == 0);
        }
        assert_eq!(bench.h.undo_label(), Some(PASTE_STEP));
        assert_eq!(PASTE_STEP, "Colar pixels");
        assert_eq!(bench.h.steps(), (2, false));
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.hole());
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start);
        bench.stays("undone");
    }
}

#[test]
fn row_10_a_cut_with_a_piece_takes_it_to_the_memory() {
    for button in [false, true] {
        let mut bench = Bench::floating();
        bench.clip_by(Clip::Cut, button);
        bench.rest(1);
        assert_eq!(bench.piece(), None);
        assert!(bench.memory() == Some((&copied(&bench.start), TO)));
        let hole = bench.hole();
        assert_image!(bench.image(), &hole);
        bench.shows_image(&hole, "the hole stays");
        assert_eq!(bench.h.steps(), (1, false));
        assert_eq!(bench.h.undo_label(), Some(CUT_STEP));
        assert_eq!(bench.marked(), Some(bench.landed_area()));
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start);
        // A pasted one has no hole: it goes back to the memory from where it is.
        let mut bench = Bench::lifting();
        bench.clip(Clip::Copy);
        bench.clip(Clip::Paste);
        bench.h.editor.move_paint_piece(TO);
        bench.clip_by(Clip::Cut, button);
        bench.rest(1);
        assert_eq!(bench.piece(), None);
        assert!(bench.memory() == Some((&copied(&bench.start), TO)));
        bench.untouched("a pasted piece");
        bench.shows_image(&bench.start, "a pasted piece");
        assert_eq!(bench.marked(), Some(bench.landed_area()));
    }
}

#[test]
fn row_11_a_paste_floats_and_lands_what_floated() {
    for button in [false, true] {
        let mut bench = Bench::lifting();
        bench.clip(Clip::Copy);
        bench.h.editor.move_paint_piece(TO);
        let moved = bench.moved();
        bench.clip_by(Clip::Paste, button);
        bench.rest(2);
        assert_image!(bench.image(), &moved, "the first one landed");
        assert_eq!(bench.h.steps(), (1, false));
        assert_eq!(bench.h.undo_label(), Some(MOVE_STEP));
        assert_eq!(bench.piece(), Some(([12, 9], [30, 25], false)));
        let both = laid(&moved, &copied(&bench.start), [12, 9], false);
        bench.shows_image(&both, "both");
        assert_eq!(bench.marked(), Some(area()));
        assert!(bench.h.shows("Pedaço colado · 30 × 25 px"));
        let hint = "arraste até o lugar · Enter pousa · Esc desiste";
        assert!(bench.h.shows(hint), "{:?}", bench.h.texts);
        // Esc: it goes, and the area around the first one is back.
        bench.h.key(Key::Escape, Modifiers::NONE);
        assert_eq!(bench.marked(), Some(bench.landed_area()));
        assert_image!(bench.image(), &moved);
        assert_eq!(bench.h.steps(), (1, false));
    }
    // Without an area: it is born floating, and given up it leaves none.
    let mut bench = Bench::lifting();
    bench.clip(Clip::Copy);
    bench.h.key(Key::Escape, Modifiers::NONE);
    assert_eq!(bench.marked(), None);
    bench.clip(Clip::Paste);
    let shown = laid(&bench.start, &copied(&bench.start), [12, 9], false);
    bench.floats(&shown, "no area");
    bench.drag([20, 20], [28, 25]);
    let at_to = laid(&bench.start, &copied(&bench.start), TO, false);
    bench.floats(&at_to, "dragged");
    bench.command(Key::Z);
    bench.goes("given up");
    bench.untouched("given up");
    assert!(bench.memory().is_some(), "it can be pasted again");
}

#[test]
fn a_key_held_copies_cuts_or_pastes_once() {
    let held = |bench: &mut Bench, clip: Clip| {
        let command = Modifiers::COMMAND | Modifiers::CTRL;
        bench.h.modifiers = command;
        // Two repeats in one slow frame, and others after it.
        bench.h.frame(vec![clip.event(), clip.event()]);
        for _ in 0..3 {
            bench.h.frame(vec![clip.event()]);
        }
        // Ctrl goes up first: what comes then is the letter alone.
        bench.h.modifiers = Modifiers::NONE;
        for _ in 0..3 {
            let letter = bench.h.key_event(clip.key(), true);
            bench.h.frame(vec![letter]);
        }
        let up = bench.h.key_event(clip.key(), false);
        bench.h.frame(vec![up]);
    };
    let mut bench = Bench::lifting();
    let colors = [bench.h.editor.studio.color, bench.h.editor.studio.second];
    held(&mut bench, Clip::Cut);
    assert_eq!(bench.h.steps(), (1, false));
    assert!(bench.memory() == Some((&copied(&bench.start), [12, 9])));
    held(&mut bench, Clip::Paste);
    assert_eq!(bench.h.steps(), (1, false), "only one paste");
    let shown = laid(&bench.hole(), &copied(&bench.start), [12, 9], false);
    bench.rest(1);
    bench.shows_image(&shown, "V alone mirrored nothing");
    held(&mut bench, Clip::Copy);
    let now = [bench.h.editor.studio.color, bench.h.editor.studio.second];
    assert_eq!(now, colors, "X alone swapped nothing");
    // Released, the keys answer again, V alone too.
    bench.h.key(Key::V, Modifiers::NONE);
    let mut mirrored = copied(&bench.start);
    mirrored.flip(Flip::Vertical);
    bench.clip(Clip::Copy);
    assert!(bench.memory() == Some((&mirrored, [12, 9])));
    // So do they when the window lost the focus with one down.
    let mut bench = Bench::lifting();
    bench.h.frame(vec![Event::Copy]);
    bench.h.frame(vec![Event::WindowFocused(false)]);
    bench.h.frame(vec![Event::WindowFocused(true)]);
    bench.mark(PixelBox::new([0, 0], [3, 3]));
    bench.h.frame(vec![Event::Copy]);
    assert_eq!(bench.memory().unwrap().0.size(), [4, 4]);
}

#[test]
fn a_slow_frame_takes_the_keys_in_their_order() {
    let command = Modifiers::COMMAND | Modifiers::CTRL;
    let mut bench = Bench::lifting();
    bench.h.modifiers = command;
    let all = bench.h.key_event(Key::A, true);
    bench.h.frame(vec![all, Event::Copy]);
    bench.h.modifiers = Modifiers::NONE;
    assert_eq!(bench.memory().unwrap().0.size(), SIZE);
    // Delete first: what is pasted after it stays.
    let mut bench = Bench::lifting();
    bench.clip(Clip::Copy);
    let delete = bench.h.key_event(Key::Delete, true);
    bench
        .h
        .frame(vec![delete.clone(), delete.clone(), Clip::Paste.event()]);
    assert_eq!(bench.piece(), Some(([12, 9], [30, 25], false)));
    assert_image!(bench.image(), &bench.hole());
    assert!(bench.h.editor.scene().entity("Caixa").is_some());
    assert_eq!(bench.h.undo_label(), Some(ERASE_STEP));
}

#[test]
fn shift_delete_is_the_cut_and_only_with_selecionar_area() {
    // On Windows it arrives as a cut, and never as Delete.
    let shift_delete = |bench: &mut Bench| {
        bench.h.modifiers = Modifiers::SHIFT;
        bench.h.frame(vec![Event::Cut]);
        // Shift goes up first, and Delete repeats alone.
        bench.h.modifiers = Modifiers::NONE;
        for pressed in [true, true, false] {
            let delete = bench.h.key_event(Key::Delete, pressed);
            bench.h.frame(vec![delete]);
        }
    };
    let mut bench = Bench::floating();
    shift_delete(&mut bench);
    assert_eq!(bench.h.steps(), (1, false), "what is under it stays");
    assert_eq!(bench.h.undo_label(), Some(CUT_STEP));
    assert!(bench.memory().is_some());
    let mut bench = Bench::lifting();
    bench.h.editor.studio.tool = PaintTool::Brush;
    bench.rest(1);
    bench.h.modifiers = Modifiers::SHIFT;
    bench.h.frame(vec![Event::Cut]);
    bench.h.modifiers = Modifiers::NONE;
    bench.untouched("the brush");
    assert!(bench.memory().is_none());
    assert!(bench.h.editor.scene().entity("Caixa").is_some());
}

#[test]
fn nothing_to_copy_keeps_what_was_copied() {
    let mut bench = Bench::lifting();
    // Nothing copied yet: a paste does nothing, whatever text the system has.
    for button in [false, true] {
        bench.clip_by(Clip::Paste, button);
        assert_eq!(bench.piece(), None);
        bench.stays("nothing to paste");
    }
    bench.clip(Clip::Cut);
    let first = copied(&bench.start);
    // A second cut finds only the hole, at rest and lifted.
    bench.clip(Clip::Cut);
    bench.clip(Clip::Copy);
    bench.h.key(Key::ArrowLeft, Modifiers::NONE);
    bench.clip(Clip::Copy);
    assert!(bench.piece().is_some());
    bench.clip(Clip::Cut);
    assert_eq!(bench.piece(), None);
    assert!(bench.memory() == Some((&first, [12, 9])));
    assert_eq!(bench.h.steps(), (1, false));
    // Without an area.
    bench.h.key(Key::Escape, Modifiers::NONE);
    assert_eq!(bench.marked(), None);
    bench.h.clipboard = None;
    for clip in [Clip::Copy, Clip::Cut] {
        for button in [false, true] {
            bench.clip_by(clip, button);
        }
    }
    assert!(bench.memory() == Some((&first, [12, 9])));
    assert_eq!(bench.h.clipboard, None, "the system keeps its own");
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn a_paste_goes_to_the_middle_of_the_view_when_its_place_does_not_show() {
    let mut bench = Bench::lifting();
    bench.mark(PixelBox::new([2, 3], [7, 6]));
    bench.clip(Clip::Copy);
    let panel = bench.h.control(panel::CANVAS).unwrap();
    let corner = bench.at([60, 44]);
    let view = &mut bench.h.editor.studio.view;
    view.zoom_about(panel, SIZE, corner, 6.);
    bench.rest(1);
    let rect = bench.rect();
    let seen = rect.intersect(panel);
    assert!(
        !seen.contains(bench.at([7, 6])),
        "the place is out of sight"
    );
    bench.clip(Clip::Paste);
    let (at, size, lifted) = bench.piece().unwrap();
    assert_eq!((size, lifted), ([6, 4], false));
    let place = super::super::super::super::box_on_screen(rect, bench.marked().unwrap(), SIZE);
    let pixel = rect.width() / SIZE[0] as f32;
    assert!(
        place.center().distance(seen.center()) < pixel,
        "{at:?}: {place:?} in {seen:?}"
    );
    // A part of the place in sight is enough.
    let mut bench = Bench::lifting();
    bench.clip(Clip::Copy);
    let held = bench.at([41, 33]);
    let view = &mut bench.h.editor.studio.view;
    view.zoom_about(panel, SIZE, held, 4.);
    bench.rest(1);
    assert!(!panel.contains(bench.at([12, 9])));
    bench.clip(Clip::Paste);
    assert_eq!(bench.piece().unwrap().0, [12, 9]);
}

#[test]
fn a_paste_crosses_to_another_texture_smaller_or_not() {
    for size in [SIZE, [32, 24], [8, 8], [200, 100]] {
        let mut bench = Bench::lifting();
        bench.clip(Clip::Copy);
        let other = PaintImage::new(size[0], size[1], [9, 80, 7, 255]).unwrap();
        other.save(&bench.root.join("Imagens/dois.png")).unwrap();
        bench.h.key(Key::F5, Modifiers::NONE);
        bench.h.editor.select(Some("Outra".into()));
        bench.rest(3);
        assert_image!(bench.text_of("dois"), other);
        assert_eq!(bench.marked(), None);
        bench.clip(Clip::Paste);
        let (at, sides, _) = bench.piece().expect("a piece");
        assert_eq!(sides, [30, 25]);
        // On 8 × 8 the place is past the image, and it goes to the middle.
        let expected = if size == [8, 8] { [-11, -9] } else { [12, 9] };
        assert_eq!(at, expected, "{size:?}");
        assert_image!(bench.text_of("dois"), other, "{size:?}: it floats");
        bench.h.key(Key::Enter, Modifiers::NONE);
        let landed = laid(&other, &copied(&bench.start), at, false);
        assert_image!(bench.text_of("dois"), landed, "{size:?}");
        assert_eq!(bench.h.undo_label(), Some(PASTE_STEP));
        let area = bench.marked().unwrap();
        assert!(area.max()[0] < size[0] && area.max()[1] < size[1]);
        assert_image!(bench.image(), &bench.start, "{size:?}: the first texture");
        // What was past the edge is still in the memory.
        assert!(bench.memory() == Some((&copied(&bench.start), [12, 9])));
    }
}

#[test]
fn the_memory_goes_to_an_image_of_the_interface_another_scene_and_another_project() {
    let mut bench = Bench::lifting_with(|project| {
        let mut image = Entity::new("Retrato", None);
        image.id = "Retrato".into();
        image.ui = Some(UiElement {
            texture: Some("dois".into()),
            ..Default::default()
        });
        project.scenes[1].entities.push(image);
    });
    let piece = copied(&bench.start);
    bench.clip(Clip::Copy);
    let scene = bench.h.editor.state.project.scenes[1].id.clone();
    bench.h.show_scene(scene);
    bench.h.editor.select(Some("Retrato".into()));
    bench.h.editor.studio.shared_edit = Some("dois".into());
    bench.h.editor.studio.tab = StudioTab::Paint;
    bench.h.editor.studio.tool = PaintTool::Area;
    bench.rest(3);
    bench.clip(Clip::Paste);
    assert_eq!(bench.piece(), Some(([12, 9], [30, 25], false)));
    bench.h.key(Key::Enter, Modifiers::NONE);
    let landed = laid(&pattern(), &piece, [12, 9], false);
    assert_image!(bench.text_of("dois"), landed);
    // Another project, over the same editor.
    let mut other = Bench::new();
    let path = other.root.join(persistence::PROJECT_FILE);
    other.h.editor.lock = None;
    bench.h.editor.save();
    bench.h.editor.open(path);
    bench.h.editor.select(Some("Caixa".into()));
    bench.h.editor.set_tab(Tab::Studio);
    bench.h.editor.studio.tab = StudioTab::Paint;
    bench.h.editor.studio.tool = PaintTool::Area;
    bench.rest(3);
    assert_image!(bench.image(), &pattern(), "the other project");
    bench.clip(Clip::Paste);
    bench.rest(1);
    assert_eq!(bench.piece(), Some(([12, 9], [30, 25], false)));
    assert!(!bench.h.unsaved());
    bench.h.key(Key::Enter, Modifiers::NONE);
    assert_image!(bench.image(), &laid(&pattern(), &piece, [12, 9], false));
}

#[test]
fn row_25_a_shared_texture_that_waits_is_only_copied() {
    for button in [false, true] {
        let mut bench = shared();
        bench.h.editor.select(Some("Outra".into()));
        bench.h.editor.studio.tool = PaintTool::Area;
        bench.rest(2);
        assert!(bench.h.shows("Pintura pausada"));
        bench.clip_by(Clip::Cut, button);
        assert!(bench.memory().is_none(), "half a cut would be a copy");
        bench.clip_by(Clip::Copy, button);
        assert!(bench.memory().is_some());
        bench.clip_by(Clip::Paste, button);
        bench.clip_by(Clip::Cut, button);
        bench.nothing_lifted("it waits");
        // Another object that begins to use the texture with the pixels in the air.
        let mut bench = Bench::floating();
        let other = bench.h.editor.scene_mut().entity_mut("Outra").unwrap();
        other.material.texture = Some("um".into());
        bench.rest(1);
        bench.clip_by(Clip::Cut, button);
        assert!(bench.memory().is_none());
        bench.clip_by(Clip::Copy, button);
        bench.clip_by(Clip::Paste, button);
        assert_eq!(bench.piece(), Some((TO, [30, 25], true)));
        assert_image!(bench.image(), &bench.start);
    }
}

#[test]
fn the_keys_of_the_clipboard_are_of_the_panel_the_field_or_the_menu_in_use() {
    let places: [(&str, Change); 7] = [
        ("the Hierarchy", |b| b.click("Objeto: Caixa")),
        ("the Library", Bench::click_library),
        ("a text field", |b| {
            b.h.editor.begin_rename();
            b.rest(3);
            assert!(b.h.editor.was_typing);
        }),
        ("a menu", |b| b.click("Textura")),
        ("a dialog", |b| {
            b.h.key(Key::F1, Modifiers::NONE);
            b.rest(3);
        }),
        ("another tool", |b| {
            b.h.editor.studio.tool = PaintTool::Brush;
            b.rest(1);
        }),
        ("a button held on the texture", |b| {
            let at = b.at([20, 20]);
            b.press_at(at);
        }),
    ];
    for (what, go) in places {
        let mut bench = Bench::lifting();
        bench.mark(PixelBox::new([0, 0], [3, 3]));
        bench.clip(Clip::Copy);
        bench.mark(area());
        go(&mut bench);
        for clip in [Clip::Cut, Clip::Copy, Clip::Paste] {
            bench.clip(clip);
            assert_eq!(bench.piece(), None, "{what} {clip:?}");
            assert_eq!(bench.memory().unwrap().0.size(), [4, 4], "{what} {clip:?}");
        }
        assert_image!(bench.image(), &bench.start, "{what}");
    }
}

#[test]
fn a_text_selected_in_the_console_keeps_its_copy() {
    let mut bench = Bench::lifting();
    bench.mark(PixelBox::new([0, 0], [3, 3]));
    bench.clip(Clip::Copy);
    bench.mark(area());
    bench.h.editor.show_dock(crate::app::DockTab::Console);
    bench.h.editor.log("mensagem");
    bench.rest(20);
    // A double click selects the word.
    let at = bench.text_at("mensagem");
    bench.move_at(at);
    for pressed in [true, false, true, false] {
        let button = bench.h.button(at, pressed);
        bench.h.frame(vec![button]);
    }
    for clip in [Clip::Copy, Clip::Cut] {
        bench.h.clipboard = None;
        bench.clip(clip);
        assert_eq!(bench.h.clipboard.as_deref(), Some("mensagem"), "{clip:?}");
        assert_eq!(bench.memory().unwrap().0.size(), [4, 4]);
        bench.untouched("the text");
    }
    // The arrows are of the pixels, and leave the text selected as it is.
    bench.h.key(Key::ArrowRight, Modifiers::SHIFT);
    bench.h.key(Key::ArrowLeft, Modifiers::SHIFT);
    bench.h.clipboard = None;
    bench.clip(Clip::Copy);
    assert_eq!(bench.h.clipboard.as_deref(), Some("mensagem"));
    assert!(bench.h.editor.land_paint_piece());
    // It has nothing to paste in.
    bench.clip(Clip::Paste);
    assert_eq!(bench.piece(), Some(([0, 0], [4, 4], false)));
    // A click elsewhere gives the copy back to the pixels.
    let at = bench.at([2, 2]);
    bench.click_at(at);
    bench.h.key(Key::ArrowRight, Modifiers::NONE);
    bench.clip(Clip::Copy);
    assert_eq!(bench.memory().unwrap().1, [1, 0]);
}

#[test]
fn a_click_on_a_label_leaves_the_copy_to_the_pixels() {
    let labels: [(&str, Change); 3] = [
        ("Ilhas UV", |_| {}),
        ("mensagem", |b| {
            b.h.editor.show_dock(crate::app::DockTab::Console);
            b.h.editor.log("mensagem");
            b.rest(20);
        }),
        // With another tool, and then the key of this one.
        ("Ilhas UV", |b| {
            b.h.editor.studio.tool = PaintTool::Brush;
            b.rest(1);
        }),
    ];
    for (label, go) in labels {
        let mut bench = Bench::lifting();
        go(&mut bench);
        let at = bench.text_at(label);
        bench.click_at(at);
        bench.h.key(Key::M, Modifiers::NONE);
        bench.clip(Clip::Copy);
        let taken = Some(CLIPBOARD_TEXT);
        assert_eq!(bench.h.clipboard.as_deref(), taken, "{label}");
        assert!(bench.memory() == Some((&copied(&bench.start), [12, 9])));
        // The arrow moves the pixels, and selects no text.
        bench.h.key(Key::ArrowRight, Modifiers::SHIFT);
        bench.h.clipboard = None;
        bench.clip(Clip::Cut);
        assert_eq!(bench.h.clipboard.as_deref(), taken, "{label}");
        assert_eq!(bench.memory().unwrap().1, [20, 9], "{label}");
        assert_eq!(bench.h.steps(), (1, false), "{label}");
    }
}

#[test]
fn the_nine_buttons_fit_a_window_of_1440_and_four_a_narrow_one() {
    let all = [
        options::COPY,
        options::CUT,
        options::PASTE,
        options::ERASE,
        options::TURN,
        options::FLIP_ACROSS,
        options::FLIP_DOWN,
        options::LAND,
        options::GIVE_UP,
    ];
    let bench = Bench::floating();
    let buttons = all.map(|name| bench.h.control(name).expect(name));
    assert!(buttons.windows(2).all(|pair| pair[0].max.x < pair[1].min.x));
    assert!(
        buttons
            .iter()
            .all(|button| button.min.y == buttons[0].min.y)
    );
    let menu = bench.h.control("Textura").unwrap();
    assert!(buttons[8].max.x < menu.min.x, "{:?} {menu:?}", buttons[8]);
    assert!(!bench.h.shows("Opções"), "{:?}", bench.h.texts);
    assert!(bench.says("#C81E3C"), "the name of the colour");
    // A window of 920 points, made narrow and then opened so, where the panels leave more room:
    // the first four, whatever else fits, and the others in the menu, without its name in the
    // first one.
    let mut narrowed = bench;
    narrowed.h.window = vec2(920., 700.);
    narrowed.rest(20);
    let mut opened = Bench::sized(vec2(920., 700.), |_| {});
    opened.h.editor.studio.tool = PaintTool::Area;
    opened.rest(2);
    opened.mark(area());
    for (bench, shown) in [(&mut narrowed, 4), (&mut opened, 5)] {
        for (index, name) in all.into_iter().enumerate() {
            assert_eq!(bench.h.shows(name), index < shown, "{name}");
        }
        assert_eq!(bench.h.shows("Opções"), shown == 5, "{:?}", bench.h.texts);
        bench.click("Opções");
        for name in &all[shown..] {
            assert!(bench.h.shows(name), "{name}: {:?}", bench.h.texts);
        }
    }
    opened.click(options::TURN);
    assert_eq!(opened.piece().map(|piece| piece.2), Some(true));
}

#[test]
fn each_button_is_on_when_it_has_what_to_work_on_and_tells_why_not() {
    let tells = |bench: &mut Bench, button: &str, tip: &str| {
        let at = bench.h.control(button).expect(button).center();
        bench.move_at(at);
        for _ in 0..3 {
            bench.h.frame_after(1., Vec::new());
        }
        assert!(bench.h.shows(tip), "{button}: {:?}", bench.h.texts);
        let away = bench.at([60, 46]);
        bench.move_at(away);
        bench.rest(2);
    };
    let paste = "Põe o pedaço copiado sobre a textura, solto, para você levar ao lugar (Ctrl+V). \
                 Se o Ctrl+V não responder, use este botão.";
    let mut bench = Bench::lifting();
    tells(&mut bench, "Copiar", "Copia os pixels da área (Ctrl+C).");
    let cut = "Copia os pixels da área e deixa o lugar transparente (Ctrl+X).";
    tells(&mut bench, "Cortar", cut);
    tells(&mut bench, "Colar", "Copie ou corte uma área primeiro.");
    bench.click("Copiar");
    tells(&mut bench, "Colar", paste);
    bench.h.key(Key::ArrowLeft, Modifiers::NONE);
    let back = "Devolve o pedaço ao lugar de onde saiu (Esc).";
    tells(&mut bench, "Desistir", back);
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.h.key(Key::Escape, Modifiers::NONE);
    assert_eq!(bench.marked(), None);
    for button in ["Copiar", "Cortar", "Apagar"] {
        tells(&mut bench, button, "Marque uma área primeiro.");
    }
    // Colar needs no area.
    tells(&mut bench, "Colar", paste);
    bench.click("Colar");
    assert_eq!(bench.piece(), Some(([12, 9], [30, 25], false)));
    tells(&mut bench, "Desistir", "Descarta o pedaço colado (Esc).");
    bench.click("Desistir");
    bench.goes("given up");
    bench.untouched("given up");
}
