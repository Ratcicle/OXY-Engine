//! The drag of Formas in the whole editor, frame by frame, with no window. The one of Gradiente
//! is in `gradient.rs`, the area every tool is held to in `area.rs` and the tool that marks it in
//! `area/marking.rs`, the Carimbo in `area/stamp.rs`, over the same bench.
use super::super::{ON_PIECE, panel};
use super::*;
use crate::{
    app::{
        Driver, Tab,
        headless::{Headless, WINDOW},
    },
    studio::{KeptOptions, StudioTab},
};
use egui::{Event, Vec2, pos2, vec2};
use oxy_core::{
    asset_import::ImportBatch,
    command::Command,
    document::{Asset, AssetKind, Entity, Layout, Primitive, Project, SceneKind, new_id},
    model_import::ModelImportRequest,
    painting::ShapeKind,
    persistence,
};
use std::path::PathBuf;

const SIZE: [u32; 2] = [64, 48];
const COLOR: [u8; 4] = [200, 30, 60, 255];
const IDLE: &str = "arraste na textura · Shift faz um quadrado";
const DRAGGING: &str = "solte para desenhar · Esc desiste";

/// Two images are the same; a failure does not write every pixel of them.
macro_rules! assert_image {
    ($found:expr, $expected:expr $(,)?) => {
        assert!($found == $expected, "another image")
    };
    ($found:expr, $expected:expr, $($why:tt)+) => {
        assert!($found == $expected, $($why)+)
    };
}

// After the macro, which they use.
mod area;
mod gradient;

/// An image with no two neighbours alike, so a pixel out of place shows.
fn pattern() -> PaintImage {
    let mut image = PaintImage::new(SIZE[0], SIZE[1], [0; 4]).unwrap();
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            image.set_pixel(x, y, [x as u8 * 3, y as u8 * 5, (x ^ y) as u8, 255]);
        }
    }
    image
}

/// The Pintura tab over a saved project: two pieces, each with an image of its own, and a second
/// scene. Formas is the tool.
struct Bench {
    h: Headless,
    root: PathBuf,
    start: PaintImage,
}

impl Drop for Bench {
    fn drop(&mut self) {
        // The lock of the open project is in the folder.
        self.h.editor.lock = None;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Bench {
    fn new() -> Self {
        Self::with(|_| {})
    }
    fn with(change: impl FnOnce(&mut Project)) -> Self {
        Self::sized(WINDOW, change)
    }
    /// In a window that opens with this size.
    fn sized(window: Vec2, change: impl FnOnce(&mut Project)) -> Self {
        let root = std::env::temp_dir().join(format!("oxy-formas-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut project = oxy_core::editing::blank_project("Formas", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        for (id, piece) in [("um", "Caixa"), ("dois", "Outra")] {
            project.assets.push(Asset {
                id: id.into(),
                name: id.into(),
                kind: AssetKind::Texture,
                path: format!("Imagens/{id}.png"),
                model: None,
            });
            std::fs::create_dir_all(root.join("Imagens")).unwrap();
            pattern()
                .save(&root.join(format!("Imagens/{id}.png")))
                .unwrap();
            let mut entity = Entity::new(piece, Some(Primitive::Cube));
            entity.id = piece.into();
            entity.material.texture = Some(id.into());
            project.scenes[0].entities.push(entity);
        }
        let mut second = project.scenes[0].clone();
        second.id = new_id();
        second.name = "Segunda".into();
        second.entities.clear();
        project.scenes.push(second);
        change(&mut project);
        let path = root.join(persistence::PROJECT_FILE);
        persistence::save_project(&path, &project).unwrap();
        let mut h = Headless::new(Project::new("Vazio"), TextureCache::default(), None);
        h.window = window;
        h.editor.open(path);
        assert!(h.editor.lock.is_some(), "{:?}", h.editor.console.messages);
        h.editor.select(Some("Caixa".into()));
        h.editor.set_tab(Tab::Studio);
        h.editor.studio.tab = StudioTab::Paint;
        h.editor.studio.tool = PaintTool::Shapes;
        h.editor.studio.color = COLOR;
        let mut bench = Self {
            h,
            root,
            start: pattern(),
        };
        bench.rest(3);
        assert_image!(bench.image(), &bench.start);
        bench
    }
    fn rest(&mut self, frames: usize) {
        for _ in 0..frames {
            self.h.frame(Vec::new());
        }
    }
    fn image(&self) -> &PaintImage {
        self.h.editor.state.images.get("um").unwrap()
    }
    fn kept(&self) -> &KeptOptions {
        &self.h.editor.studio.options.kept
    }
    /// Where the image is drawn.
    fn rect(&self) -> Rect {
        let area = self.h.control(panel::CANVAS).expect("the texture panel");
        self.h.editor.studio.view.image_rect(area, SIZE)
    }
    /// The middle of a pixel of the image, on the screen.
    fn at(&self, pixel: [i64; 2]) -> Pos2 {
        let rect = self.rect();
        rect.min
            + vec2(
                (pixel[0] as f32 + 0.5) / SIZE[0] as f32 * rect.width(),
                (pixel[1] as f32 + 0.5) / SIZE[1] as f32 * rect.height(),
            )
    }
    fn press_at(&mut self, at: Pos2) {
        self.h.frame(vec![Event::PointerMoved(at)]);
        self.h.frame(vec![self.h.button(at, true)]);
    }
    fn move_at(&mut self, at: Pos2) {
        self.h.frame(vec![Event::PointerMoved(at)]);
    }
    fn release_at(&mut self, at: Pos2) {
        self.h.frame(vec![self.h.button(at, false)]);
        self.rest(2);
    }
    /// Presses at `from` and drags to `to`, with the button still down.
    fn hold(&mut self, from: [i64; 2], to: [i64; 2]) {
        let (from, to) = (self.at(from), self.at(to));
        self.press_at(from);
        self.move_at(from.lerp(to, 0.5));
        self.move_at(to);
    }
    fn drag(&mut self, from: [i64; 2], to: [i64; 2]) {
        self.hold(from, to);
        let to = self.at(to);
        self.release_at(to);
    }
    fn command(&mut self, key: Key) {
        self.h.key(key, Modifiers::COMMAND | Modifiers::CTRL);
    }
    /// The image of the start with the shape the options ask for in `area`, as the core draws
    /// it.
    fn drawn(&self, area: PixelBox) -> PaintImage {
        self.drawn_on(&self.start, area)
    }
    fn drawn_on(&self, on: &PaintImage, area: PixelBox) -> PaintImage {
        let kept = self.kept();
        let shape = Shape {
            kind: kept.shape,
            area,
            outline: kept.outline.then_some(kept.thickness),
        };
        let studio = &self.h.editor.studio;
        let mut image = on.clone();
        image
            .shape(&shape, studio.color, studio.options.opacity, None)
            .unwrap();
        image
    }
    fn dragging(&self) -> bool {
        self.h.editor.studio.drag.is_some()
    }
    fn says(&self, text: &str) -> bool {
        self.h.texts.iter().any(|drawn| drawn.contains(text))
    }
    /// Nothing is left of the drag: the pixels, the undo and the mark of something to save are
    /// as before it, and the button still held, or going up, does nothing.
    fn given_up(&mut self, why: &str) {
        assert!(!self.dragging(), "{why}");
        assert_image!(self.image(), &self.start, "{why}");
        let at = self.at([50, 40]);
        self.move_at(at);
        assert!(!self.dragging(), "{why}: the held button");
        self.release_at(at);
        assert_image!(self.image(), &self.start, "{why}: after the release");
        assert_eq!(self.h.steps(), (0, false), "{why}");
        assert!(!self.h.editor.state.images.has_dirty(), "{why}");
    }
    /// Puts the pointer over the piece, somewhere in the view right of the texture.
    fn on_piece(&mut self) -> Pos2 {
        let from = self.h.control(panel::CANVAS).unwrap().right() as i32 + 20;
        for y in (200..700).step_by(40) {
            for x in (from..WINDOW.x as i32).step_by(40) {
                let at = pos2(x as f32, y as f32);
                self.move_at(at);
                if self.h.editor.studio.hover_uv.is_some() {
                    return at;
                }
            }
        }
        panic!("the piece is not on screen");
    }
    /// The next press draws again.
    fn draws_again(&mut self) {
        self.drag([4, 4], [9, 9]);
        assert_image!(self.image(), &self.drawn(PixelBox::new([4, 4], [9, 9])));
        assert_eq!(self.h.steps(), (1, false));
    }
}

#[test]
fn a_shape_is_the_one_the_core_draws_and_one_step_of_the_undo() {
    for shape in [ShapeKind::Rect, ShapeKind::Ellipse] {
        for outline in [false, true] {
            let mut bench = Bench::new();
            bench.h.editor.studio.options.kept = KeptOptions {
                shape,
                outline,
                thickness: 3,
                ..Default::default()
            };
            bench.h.editor.studio.options.opacity = 0.6;
            let area = PixelBox::new([10, 6], [41, 25]);
            bench.hold([41, 25], [10, 6]);
            // The preview is already the shape, in the pixels the panel and the piece show.
            let drawn = bench.drawn(area);
            assert!(drawn != bench.start);
            assert_image!(bench.image(), &drawn, "{shape:?} {outline}");
            assert_eq!(bench.h.steps(), (0, true));
            let to = bench.at([10, 6]);
            bench.release_at(to);
            assert_image!(bench.image(), &drawn, "{shape:?} {outline}");
            assert_eq!(bench.h.steps(), (1, false));
            bench.command(Key::Z);
            assert_image!(bench.image(), &bench.start);
            assert_eq!(bench.h.steps(), (0, false));
            bench.command(Key::Y);
            assert_image!(bench.image(), &drawn);
            assert_eq!(bench.h.steps(), (1, false));
        }
    }
}

#[test]
fn a_click_draws_one_pixel() {
    let mut bench = Bench::new();
    let at = bench.at([20, 10]);
    bench.press_at(at);
    bench.release_at(at);
    let mut expected = bench.start.clone();
    expected.set_pixel(20, 10, COLOR);
    assert_image!(bench.image(), &expected);
    assert_eq!(bench.h.steps(), (1, false));
    // So does one whose press and release come in one frame.
    let at = bench.at([30, 10]);
    bench.move_at(at);
    let both = vec![bench.h.button(at, true), bench.h.button(at, false)];
    bench.h.frame(both);
    bench.rest(2);
    expected.set_pixel(30, 10, COLOR);
    assert_image!(bench.image(), &expected);
    assert_eq!(bench.h.steps(), (2, false));
}

#[test]
fn the_panel_and_the_piece_get_the_preview_and_a_resting_pointer_sends_nothing() {
    let mut bench = Bench::new();
    let before = bench.h.editor.studio.canvas_uploads;
    bench.hold([4, 4], [20, 20]);
    bench.rest(2);
    // The press, the middle and the end.
    assert_eq!(bench.h.editor.studio.canvas_uploads, before + 3);
    bench.rest(10);
    assert_eq!(bench.h.editor.studio.canvas_uploads, before + 3);
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.rest(1);
    // The pixels of before go back to the panel too.
    assert_eq!(bench.h.editor.studio.canvas_uploads, before + 4);
}

#[test]
fn shift_makes_a_square_in_the_four_directions() {
    for (to, area) in [
        ([40, 25], [[20, 20], [40, 40]]),
        ([4, 25], [[4, 20], [20, 36]]),
        ([4, 15], [[4, 4], [20, 20]]),
        ([25, 4], [[20, 4], [36, 20]]),
    ] {
        let mut bench = Bench::new();
        bench.h.modifiers = Modifiers::SHIFT;
        bench.hold([20, 20], to);
        let square = bench.drawn(PixelBox::new(area[0], area[1]));
        assert_image!(bench.image(), &square, "{to:?}");
        // Shift counts at each frame, not only at the press.
        bench.h.modifiers = Modifiers::NONE;
        bench.rest(1);
        let free = PixelBox::new([20, 20], to.map(|at| at as u32));
        assert_image!(bench.image(), &bench.drawn(free), "{to:?}");
        bench.h.modifiers = Modifiers::SHIFT;
        let to = bench.at(to);
        bench.release_at(to);
        assert_image!(bench.image(), &square);
        assert_eq!(bench.h.steps(), (1, false));
    }
}

#[test]
fn the_box_takes_both_corners_and_stops_at_the_image() {
    let plain = |from, to| shape_box(from, to, SIZE, false);
    assert_eq!(plain([3, 4], [3, 4]), PixelBox::new([3, 4], [3, 4]));
    assert_eq!(plain([9, 8], [3, 4]), PixelBox::new([3, 4], [9, 8]));
    assert_eq!(plain([3, 4], [99, -7]), PixelBox::new([3, 0], [63, 4]));
    assert_eq!(plain([-5, -5], [0, 0]), PixelBox::new([0, 0], [0, 0]));
    // A square stays one at the edge of the image.
    let square = |from, to| shape_box(from, to, SIZE, true);
    assert_eq!(square([3, 4], [3, 4]), PixelBox::new([3, 4], [3, 4]));
    assert_eq!(
        square([10, 40], [60, 41]),
        PixelBox::new([10, 40], [17, 47])
    );
    assert_eq!(
        square([10, 10], [-90, 12]),
        PixelBox::new([0, 10], [10, 20])
    );
    assert_eq!(
        square([63, 47], [900, 900]),
        PixelBox::new([63, 47], [63, 47])
    );
    // Straight along the last row, or the last column, it grows to the side with room; along
    // the first, down or right, as anywhere it fits.
    assert_eq!(
        square([10, 47], [40, 47]),
        PixelBox::new([10, 17], [40, 47])
    );
    assert_eq!(
        square([63, 10], [63, 30]),
        PixelBox::new([43, 10], [63, 30])
    );
    assert_eq!(square([10, 0], [40, 0]), PixelBox::new([10, 0], [40, 30]));
    assert_eq!(
        square([10, 17], [40, 17]),
        PixelBox::new([10, 17], [40, 47])
    );
    for to in [[i64::MIN; 2], [i64::MAX; 2], [i64::MIN, i64::MAX]] {
        for square in [false, true] {
            let area = shape_box([30, 20], to, SIZE, square);
            assert!(area.inside(SIZE));
            assert!(!square || area.width() == area.height());
        }
    }
}

#[test]
fn a_drag_goes_on_past_the_image_and_one_that_starts_outside_draws_nothing() {
    let mut bench = Bench::new();
    let from = bench.at([50, 30]);
    bench.press_at(from);
    // Out of the panel, over the piece.
    let out = pos2(WINDOW.x - 60., bench.at([0, 20]).y);
    bench.move_at(out);
    assert_image!(
        bench.image(),
        &bench.drawn(PixelBox::new([50, 20], [63, 30]))
    );
    assert!(bench.says(DRAGGING));
    // Back in, and out of the window.
    let back = bench.at([40, 40]);
    bench.move_at(back);
    bench.h.frame(vec![Event::PointerGone]);
    let drawn = bench.drawn(PixelBox::new([40, 30], [50, 40]));
    assert_image!(bench.image(), &drawn);
    bench.move_at(back);
    bench.release_at(back);
    assert_image!(bench.image(), &drawn);
    assert_eq!(bench.h.steps(), (1, false));

    // As the brush, a press beside the image starts nothing, not even on reaching it.
    let mut bench = Bench::new();
    let area = bench.h.control(panel::CANVAS).unwrap();
    bench.h.editor.studio.view.step(area, SIZE, false);
    bench.rest(1);
    let rect = bench.rect();
    let beside = pos2(rect.left() - 10., rect.center().y);
    assert!(area.contains(beside) && !rect.contains(beside));
    bench.press_at(beside);
    let inside = bench.at([20, 20]);
    bench.move_at(inside);
    assert!(!bench.dragging());
    bench.given_up("a press beside the image");
}

#[test]
fn the_zoom_and_the_pan_do_not_move_the_first_corner() {
    let mut bench = Bench::new();
    bench.hold([10, 10], [20, 20]);
    let pointer = bench.at([20, 20]);
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0., 120.),
        modifiers: Modifiers::NONE,
    };
    let before = bench.rect();
    bench.h.frame(vec![wheel]);
    bench.rest(30);
    assert!(bench.rect().width() > before.width() * 1.1);
    let under = pixel_at(bench.rect(), SIZE, pointer);
    assert_eq!(under, [20, 20], "the zoom keeps what is under the pointer");
    let area = bench.h.control(panel::CANVAS).unwrap();
    bench.h.editor.studio.view.pan(area, SIZE, vec2(-60., -40.));
    bench.rest(1);
    let under = pixel_at(bench.rect(), SIZE, pointer);
    assert_ne!(under, [20, 20]);
    let area = PixelBox::new([10, 10], under.map(|at| at as u32));
    assert_image!(bench.image(), &bench.drawn(area));
    let to = bench.at([30, 15]);
    bench.move_at(to);
    bench.release_at(to);
    let area = PixelBox::new([10, 10], [30, 15]);
    assert_image!(bench.image(), &bench.drawn(area));
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn escape_gives_the_drag_up_with_the_button_held() {
    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    assert!(bench.image() != &bench.start);
    bench.h.key(Key::Escape, Modifiers::NONE);
    // Esc did only that: the piece is still selected.
    assert_eq!(bench.h.editor.selected.as_deref(), Some("Caixa"));
    bench.given_up("Esc");
    bench.draws_again();
}

#[test]
fn the_undo_keys_give_up_the_drag_and_nothing_else() {
    let shift_z = (
        Key::Z,
        Modifiers::COMMAND | Modifiers::CTRL | Modifiers::SHIFT,
    );
    let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
    for (key, modifiers) in [(Key::Z, ctrl), (Key::Y, ctrl), shift_z] {
        let mut bench = Bench::new();
        // Two shapes, one of them undone: there is a step to undo and one to redo.
        bench.drag([1, 1], [3, 3]);
        let one = bench.image().clone();
        bench.drag([5, 1], [8, 3]);
        bench.command(Key::Z);
        assert_image!(bench.image(), &one);
        bench.hold([10, 10], [30, 30]);
        assert!(bench.image() != &one);
        bench.h.modifiers = modifiers;
        let press = bench.h.key_event(key, true);
        bench.h.frame(vec![press.clone()]);
        assert!(!bench.dragging(), "{key:?}");
        assert_image!(bench.image(), &one, "{key:?}");
        // The key held a little longer repeats: the same press, which undoes nothing more.
        for _ in 0..5 {
            bench.h.frame(vec![press.clone()]);
        }
        let up = bench.h.key_event(key, false);
        bench.h.frame(vec![up]);
        bench.h.modifiers = Modifiers::NONE;
        let to = bench.at([30, 30]);
        bench.release_at(to);
        assert_image!(bench.image(), &one, "{key:?}");
        assert_eq!(bench.h.steps(), (1, false), "{key:?}");
        // The next press is an undo, or a redo, as always.
        bench.h.key(key, modifiers);
        assert!(bench.image() != &one, "{key:?}");
        let steps = if (key, modifiers) == (Key::Z, ctrl) {
            0
        } else {
            2
        };
        assert_eq!(bench.h.steps(), (steps, false), "{key:?}");
    }
}

#[test]
fn a_save_in_the_middle_writes_no_preview_and_the_release_is_one_step() {
    for by_agent in [false, true] {
        let mut bench = Bench::new();
        // A step of before the drag, which the save writes.
        bench.drag([1, 1], [3, 3]);
        let saved = bench.image().clone();
        bench.hold([10, 10], [30, 30]);
        if by_agent {
            assert!(bench.h.editor.save_from("Agente: "));
        } else {
            bench.command(Key::S);
        }
        let file = bench.root.join("Imagens/um.png");
        assert_image!(
            PaintImage::load(&file).unwrap(),
            saved,
            "{:?}",
            bench.h.editor.console.messages
        );
        // The drag goes on.
        bench.rest(1);
        assert!(bench.dragging());
        let drawn = bench.drawn_on(&saved, PixelBox::new([10, 10], [30, 30]));
        assert_image!(bench.image(), &drawn);
        let to = bench.at([30, 30]);
        bench.release_at(to);
        assert_image!(bench.image(), &drawn);
        assert_eq!(bench.h.steps(), (2, false));
        assert!(bench.h.editor.state.images.is_dirty("um"));
        bench.command(Key::Z);
        assert_image!(bench.image(), &saved);
        assert_eq!(bench.h.steps(), (1, false));
    }
}

#[test]
fn giving_up_after_a_save_leaves_the_saved_pixels() {
    let mut bench = Bench::new();
    bench.hold([10, 10], [30, 30]);
    bench.command(Key::S);
    bench.rest(2);
    assert!(bench.dragging());
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.given_up("Esc after a save");
    bench.draws_again();
}

#[test]
fn an_image_changed_outside_that_a_save_reads_is_not_drawn_over() {
    for by_agent in [false, true] {
        let mut bench = Bench::new();
        bench.hold([10, 10], [30, 30]);
        // Another program writes the file, and the save reads it before writing.
        let file = bench.root.join("Imagens/um.png");
        let outside = PaintImage::new(SIZE[0], SIZE[1], [9, 9, 9, 255]).unwrap();
        outside.save(&file).unwrap();
        if by_agent {
            assert!(bench.h.editor.save_from("Agente: "));
        } else {
            bench.command(Key::S);
        }
        bench.rest(1);
        let messages = &bench.h.editor.console.messages;
        assert!(
            messages
                .iter()
                .any(|line| line.contains("foi lido de novo")),
            "{messages:?}"
        );
        assert_image!(PaintImage::load(&file).unwrap(), outside);
        bench.start = outside;
        bench.given_up("a file changed outside");
    }
}

#[test]
fn an_agents_import_gives_the_drag_up_and_is_its_own_step() {
    // Another project, with an image and a model.
    let from = std::env::temp_dir().join(format!("oxy-formas-{}", new_id()));
    std::fs::create_dir_all(&from).unwrap();
    let image = from.join("Nova.png");
    pattern().save(&image).unwrap();
    let mut other = oxy_core::editing::blank_project("Outro", SceneKind::ThreeD).unwrap();
    other.layout = Layout::Tree;
    let piece = Entity::new("Bloco", Some(Primitive::Cube));
    let (scene, id) = (other.start_scene.clone(), piece.id.clone());
    other.scene_mut(&scene).unwrap().entities.push(piece);
    other.save_model(&scene, &id, "Bloco").unwrap();
    persistence::save_project(&from.join(persistence::PROJECT_FILE), &other).unwrap();
    let model = from.join("Bloco.modelo.json");
    assert!(model.is_file());

    for (path, label) in [
        (image, "Agente: Importar recurso"),
        (model, "Agente: Importar modelo"),
    ] {
        let mut bench = Bench::new();
        bench.hold([10, 10], [30, 30]);
        let asked = serde_json::json!({ "path": path });
        let editor = &mut bench.h.editor;
        match ModelImportRequest::parse(&asked).unwrap() {
            Some(request) => editor.import_model_agent(request),
            None => {
                let scene = editor.scene_id.clone();
                editor.import_agent(&ImportBatch::parse(&asked).unwrap(), &scene)
            }
        }
        .unwrap();
        assert!(!bench.dragging(), "{label}");
        assert_image!(bench.image(), &bench.start, "{label}");
        let to = bench.at([40, 40]);
        bench.move_at(to);
        bench.release_at(to);
        assert_image!(bench.image(), &bench.start, "{label}");
        assert_eq!(bench.h.steps(), (1, false), "{label}");
        assert_eq!(bench.h.undo_label(), Some(label));
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start, "{label}");
        assert_eq!(bench.h.steps(), (0, false), "{label}");
    }
    std::fs::remove_dir_all(&from).unwrap();
}

#[test]
fn an_agents_batch_gives_the_drag_up_and_is_its_own_step() {
    let rename = || {
        vec![Command::RenameProject {
            name: "Do agente".into(),
        }]
    };
    let mut bench = Bench::new();
    bench.hold([10, 10], [30, 30]);
    // The channel itself waits while the person drags; a batch that lands anyway is whole.
    bench.h.editor.execute_agent(&rename()).unwrap();
    assert!(!bench.dragging());
    assert_image!(bench.image(), &bench.start);
    assert_eq!(bench.h.steps(), (1, false));
    let to = bench.at([40, 40]);
    bench.move_at(to);
    bench.release_at(to);
    assert_image!(bench.image(), &bench.start);
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.h.editor.state.project.name, "Do agente");
    // Its undo undoes the batch, not the shape that is being dragged.
    bench.hold([10, 10], [30, 30]);
    let undone = bench.h.editor.agent_undo(false).unwrap();
    assert!(undone.is_some());
    assert_eq!(bench.h.editor.state.project.name, "Formas");
    bench.given_up("the agent's undo");
    // A refused batch changes nothing, the drag included.
    let mut bench = Bench::new();
    bench.hold([10, 10], [30, 30]);
    let unknown = Command::SetStartScene { scene: new_id() };
    assert!(bench.h.editor.execute_agent(&[unknown]).is_err());
    bench.given_up("a refused batch");
}

#[test]
fn losing_the_focus_gives_the_drag_up() {
    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    bench.h.focused = false;
    bench.rest(1);
    assert!(!bench.dragging());
    assert_image!(bench.image(), &bench.start);
    bench.h.focused = true;
    bench.rest(1);
    bench.given_up("the focus");
    bench.draws_again();
}

#[test]
fn a_focus_lost_and_back_in_one_frame_gives_the_drag_up() {
    // A window of the system that came and went: the button went up there, or here too late.
    for released in [false, true] {
        let mut bench = Bench::new();
        bench.hold([4, 4], [30, 30]);
        let to = bench.at([30, 30]);
        let mut events = vec![Event::WindowFocused(false), Event::WindowFocused(true)];
        if released {
            events.push(bench.h.button(to, false));
        }
        bench.h.frame(events);
        bench.given_up("the focus, for an instant");
        bench.draws_again();
    }
    // One let go before the focus went away is done.
    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    let to = bench.at([30, 30]);
    let events = vec![bench.h.button(to, false), Event::WindowFocused(false)];
    bench.h.focused = false;
    bench.h.frame(events);
    bench.rest(2);
    let area = PixelBox::new([4, 4], [30, 30]);
    assert_image!(bench.image(), &bench.drawn(area));
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn a_press_with_no_release_before_it_gives_the_drag_up_and_begins_another() {
    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    let at = bench.at([40, 10]);
    let press = bench.h.button(at, true);
    bench.h.frame(vec![press]);
    bench.release_at(at);
    let area = PixelBox::new([40, 10], [40, 10]);
    assert_image!(bench.image(), &bench.drawn(area));
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn a_shape_ends_where_the_button_went_up() {
    // A slow frame holds what the hand did after it.
    let mut bench = Bench::new();
    bench.hold([4, 4], [20, 20]);
    let (end, after) = (bench.at([30, 15]), bench.at([50, 40]));
    let events = vec![bench.h.button(end, false), Event::PointerMoved(after)];
    bench.h.frame(events);
    bench.rest(2);
    let first = bench.drawn(PixelBox::new([4, 4], [30, 15]));
    assert_image!(bench.image(), &first);
    assert_eq!(bench.h.steps(), (1, false));
    bench.command(Key::Z);

    // Shift counts as it was then too.
    bench.h.modifiers = Modifiers::SHIFT;
    bench.hold([4, 4], [30, 15]);
    let release = bench.h.button(end, false);
    bench.h.modifiers = Modifiers::NONE;
    bench.h.frame(vec![release]);
    bench.rest(2);
    let square = PixelBox::new([4, 4], [30, 30]);
    assert_image!(bench.image(), &bench.drawn(square));
    bench.command(Key::Z);

    // The key of another tool comes after it, and does not take the shape away.
    bench.hold([4, 4], [20, 20]);
    let letter = bench.h.key_event(Key::B, true);
    let events = vec![bench.h.button(end, false), letter];
    bench.h.frame(events);
    let letter = bench.h.key_event(Key::B, false);
    bench.h.frame(vec![letter]);
    bench.rest(1);
    assert_image!(bench.image(), &first);
    bench.command(Key::Z);
    bench.h.editor.studio.tool = PaintTool::Shapes;

    // So does the press of the next shape, which is a step of its own.
    bench.hold([4, 4], [20, 20]);
    let events = vec![
        Event::PointerMoved(end),
        bench.h.button(end, false),
        bench.h.button(after, true),
    ];
    bench.h.frame(events);
    assert!(bench.dragging());
    let last = bench.at([55, 44]);
    bench.move_at(last);
    bench.release_at(last);
    let second = bench.drawn_on(&first, PixelBox::new([50, 40], [55, 44]));
    assert_image!(bench.image(), &second);
    assert_eq!(bench.h.steps(), (2, false));
    bench.command(Key::Z);
    assert_image!(bench.image(), &first);
    bench.command(Key::Z);

    // A press beside the image does not keep the shape going.
    bench.hold([4, 4], [20, 20]);
    let beside = pos2(WINDOW.x - 60., 400.);
    let events = vec![bench.h.button(end, false), bench.h.button(beside, true)];
    bench.h.frame(events);
    assert!(!bench.dragging());
    assert_image!(bench.image(), &first);
}

#[test]
fn no_key_edits_the_scene_in_the_step_of_a_drag() {
    let pieces = |bench: &Bench| bench.h.editor.scene().entities.len();
    let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
    for (key, modifiers) in [
        (Key::Delete, Modifiers::NONE),
        (Key::D, ctrl),
        (Key::F2, Modifiers::NONE),
    ] {
        let mut bench = Bench::new();
        let before = pieces(&bench);
        bench.hold([4, 4], [30, 30]);
        bench.h.key(key, modifiers);
        assert!(bench.dragging() && !bench.h.renames(), "{key:?}");
        let to = bench.at([30, 30]);
        bench.release_at(to);
        let area = PixelBox::new([4, 4], [30, 30]);
        assert_image!(bench.image(), &bench.drawn(area), "{key:?}");
        assert_eq!(pieces(&bench), before, "{key:?}");
        assert_eq!(bench.h.steps(), (1, false), "{key:?}");
        assert_eq!(bench.h.undo_label(), Some("Desenhar forma"), "{key:?}");
    }
    // Once it is given up the keys are back, and what they do has not the name of the shape.
    let mut bench = Bench::new();
    let before = pieces(&bench);
    bench.hold([4, 4], [30, 30]);
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.h.key(Key::Delete, Modifiers::NONE);
    assert_eq!(pieces(&bench), before - 1);
    bench.release_at(pos2(300., 400.));
    assert_eq!(bench.h.steps(), (1, false));
    assert_ne!(bench.h.undo_label(), Some("Desenhar forma"));
}

type Change = fn(&mut Bench);

#[test]
fn another_tool_tab_piece_texture_or_scene_gives_the_drag_up() {
    let changes: [(&str, Change, Change); 6] = [
        (
            "tool",
            |b| b.h.editor.studio.tool = PaintTool::Brush,
            |b| b.h.editor.studio.tool = PaintTool::Shapes,
        ),
        (
            "tab of the Studio",
            |b| b.h.editor.studio.tab = StudioTab::Uv,
            |b| b.h.editor.studio.tab = StudioTab::Paint,
        ),
        (
            "mode",
            |b| b.h.editor.set_tab(Tab::Scene),
            |b| b.h.editor.set_tab(Tab::Studio),
        ),
        (
            "piece",
            |b| b.h.editor.select(Some("Outra".into())),
            |b| b.h.editor.select(Some("Caixa".into())),
        ),
        (
            "no piece",
            |b| b.h.editor.select(None),
            |b| b.h.editor.select(Some("Caixa".into())),
        ),
        (
            "game",
            |b| {
                let scene = b.h.editor.scene_id.clone();
                b.h.editor.start_with(&scene, Driver::Person).unwrap();
            },
            |b| {
                b.h.stop_test();
            },
        ),
    ];
    for (what, change, back) in changes {
        let mut bench = Bench::new();
        bench.hold([4, 4], [30, 30]);
        assert!(bench.image() != &bench.start, "{what}");
        change(&mut bench);
        bench.rest(2);
        assert!(!bench.dragging(), "{what}");
        assert_image!(bench.image(), &bench.start, "{what}");
        assert_eq!(
            bench
                .h
                .editor
                .state
                .images
                .get("dois")
                .unwrap_or(&bench.start),
            &bench.start
        );
        back(&mut bench);
        bench.rest(2);
        bench.given_up(what);
        bench.draws_again();
    }
    // With the brush chosen in the middle, the held button does not paint either.
    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    bench.h.editor.studio.tool = PaintTool::Brush;
    for to in [[31, 31], [20, 35], [10, 40]] {
        let to = bench.at(to);
        bench.move_at(to);
    }
    bench.given_up("the brush");

    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    let scene = bench.h.editor.state.project.scenes[1].id.clone();
    bench.h.show_scene(scene);
    assert_image!(bench.image(), &bench.start);
    bench.rest(2);
    assert!(!bench.dragging());
    assert_image!(bench.image(), &bench.start);
    let to = pos2(300., 400.);
    bench.release_at(to);
    assert_eq!(bench.h.steps(), (0, false));
}

#[test]
fn another_texture_on_the_piece_gives_the_drag_up() {
    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    let other = |editor: &mut Editor| {
        let piece = editor.scene_mut().entity_mut("Caixa").unwrap();
        piece.material.texture = Some("dois".into());
        Ok::<_, String>(())
    };
    bench.h.editor.own_step("Trocar", other).unwrap();
    assert!(!bench.dragging());
    assert_image!(bench.image(), &bench.start);
    bench.rest(2);
    let to = bench.at([40, 40]);
    bench.release_at(to);
    assert_image!(bench.image(), &bench.start);
    let dois = bench.h.editor.state.images.get("dois");
    assert_eq!(dois, Some(&bench.start));
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn a_texture_of_another_size_gives_the_drag_up() {
    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    let smaller = bench.start.scaled([16, 12]).unwrap();
    let resized = smaller.clone();
    bench
        .h
        .editor
        .own_step("Mudar o tamanho da textura", |editor| {
            *editor.state.images.get_mut("um").unwrap() = resized;
            Ok::<_, String>(())
        })
        .unwrap();
    assert!(!bench.dragging());
    let pointer = bench.at([5, 5]);
    bench.move_at(pointer);
    bench.release_at(pointer);
    assert_image!(bench.image(), &smaller);
    assert_eq!(bench.h.steps(), (1, false));
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
}

#[test]
fn leaving_the_project_in_the_middle_asks_nothing_about_the_shape() {
    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    bench.h.close = true;
    bench.rest(1);
    bench.h.close = false;
    assert!(!bench.dragging());
    assert!(bench.h.closes(), "nothing to save");

    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    bench.h.go_home();
    assert!(!bench.dragging());
    assert!(!bench.h.editor.state.images.contains_key("um"), "it left");
}

#[test]
fn a_release_the_panel_did_not_see_gives_the_drag_up() {
    let mut bench = Bench::new();
    bench.hold([4, 4], [30, 30]);
    // A drag left behind with the button already up.
    let drag = bench.h.editor.studio.drag.take();
    let to = bench.at([30, 30]);
    let up = vec![bench.h.button(to, false)];
    bench.h.frame(up);
    let start = bench.start.clone();
    assert_eq!(bench.h.steps(), (1, false));
    bench.h.editor.studio.drag = drag;
    bench.rest(1);
    assert!(!bench.dragging());
    assert_image!(bench.image(), &start);
}

#[test]
fn a_shape_stays_in_the_selected_faces() {
    let mut bench = Bench::new();
    let faces = {
        let mesh = bench.h.editor.model_source().unwrap();
        vec![mesh.data().faces[0].id]
    };
    bench.h.editor.select_mesh_faces(faces);
    bench.h.editor.studio.options.face_lock = true;
    bench.rest(1);
    assert!(bench.says("Formas · retângulo · nas faces selecionadas"));
    let mask = bench.h.editor.qa_selected_faces_mask().unwrap();
    bench.drag([0, 0], [63, 47]);
    let mut expected = bench.start.clone();
    let all = Shape {
        kind: ShapeKind::Rect,
        area: PixelBox::image(SIZE),
        outline: None,
    };
    expected.shape(&all, COLOR, 1., Some(&mask)).unwrap();
    assert!(mask.count() > 0 && mask.count() < (SIZE[0] * SIZE[1]) as usize);
    assert_image!(bench.image(), &expected);
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn a_transparent_colour_erases() {
    let mut bench = Bench::new();
    bench.h.editor.studio.color = [0; 4];
    bench.drag([4, 4], [8, 8]);
    assert_eq!(bench.image().pixel(6, 6)[3], 0);
    assert_eq!(bench.image().pixel(9, 9), bench.start.pixel(9, 9));
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn a_shared_texture_waits_for_the_choice() {
    let mut bench = Bench::with(|project| {
        project.scenes[0]
            .entity_mut("Outra")
            .unwrap()
            .material
            .texture = Some("um".into());
    });
    bench.drag([4, 4], [30, 30]);
    assert_image!(bench.image(), &bench.start);
    assert_eq!(bench.h.steps(), (0, false));
    bench.h.editor.studio.shared_edit = Some("um".into());
    bench.rest(2);
    bench.draws_again();
}

#[test]
fn over_the_piece_the_line_says_where_to_draw_and_a_drag_does_nothing() {
    let mut bench = Bench::new();
    let at = bench.on_piece();
    bench.rest(1);
    assert!(bench.says(ON_PIECE), "{:?}", bench.h.texts);
    bench.press_at(at);
    bench.move_at(at + vec2(15., 15.));
    bench.move_at(at + vec2(30., 30.));
    assert!(!bench.dragging());
    assert!(bench.says("Formas · retângulo"));
    bench.given_up("over the piece");
}

#[test]
fn over_the_piece_where_to_draw_fits_after_the_widest_title_and_no_ring_is_drawn() {
    let mut bench = Bench::new();
    let faces = vec![bench.h.editor.model_source().unwrap().data().faces[0].id];
    bench.h.editor.select_mesh_faces(faces);
    bench.h.editor.studio.options.face_lock = true;
    bench.h.editor.studio.options.opacity = 0.6;
    bench.h.editor.studio.options.kept = KeptOptions {
        outline: true,
        thickness: 64,
        banded: true,
        bands: 256,
        ..Default::default()
    };
    let at = bench.on_piece();
    let rings = |bench: &Bench| {
        let drawn = bench.h.shapes.iter().map(|clipped| &clipped.shape);
        drawn
            .filter(|shape| {
                matches!(shape, egui::Shape::Circle(ring)
                    if ring.center == at && [RING, RING_SHADOW].contains(&ring.stroke))
            })
            .count()
    };
    for (tool, title) in [
        (PaintTool::Shapes, "Formas · retângulo · contorno 64 px"),
        (
            PaintTool::Gradient,
            "Gradiente · até a segunda cor · 256 faixas",
        ),
    ] {
        bench.h.editor.studio.tool = tool;
        bench.rest(2);
        assert!(bench.h.shows(title), "{:?}", bench.h.texts);
        assert!(bench.h.shows(ON_PIECE), "{title}: {:?}", bench.h.texts);
        assert_eq!(rings(&bench), 0, "{title}");
        // With Alt a click there picks a colour.
        bench.h.modifiers = Modifiers::ALT;
        bench.rest(1);
        assert_eq!(rings(&bench), 2, "{title}");
        bench.h.modifiers = Modifiers::NONE;
    }
}

#[test]
fn the_status_line_tells_the_shape_and_its_size() {
    let mut bench = Bench::new();
    assert!(
        bench.says("Formas · retângulo") && bench.says(IDLE),
        "{:?}",
        bench.h.texts
    );
    bench.h.editor.studio.options.kept = KeptOptions {
        shape: ShapeKind::Ellipse,
        outline: true,
        thickness: 2,
        ..Default::default()
    };
    bench.rest(1);
    assert!(bench.says("Formas · elipse · contorno 2 px"));
    assert!(bench.says("arraste na textura · Shift faz um círculo"));
    bench.hold([0, 0], [39, 19]);
    bench.rest(1);
    assert!(
        bench.says("Formas · elipse · 40 × 20 px"),
        "{:?}",
        bench.h.texts
    );
    assert!(bench.says(DRAGGING));
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.rest(1);
    assert!(bench.says("Formas · elipse · contorno 2 px"));
    assert!(!bench.says(DRAGGING));
}

#[test]
fn the_guide_line_goes_around_the_box_while_dragging() {
    let guides = |bench: &Bench| {
        let around = Rect::from_min_max(
            zoom::position_of(bench.rect(), [10. / 64., 6. / 48.]),
            zoom::position_of(bench.rect(), [21. / 64., 16. / 48.]),
        );
        let is_guide = |shape: &egui::Shape| {
            matches!(shape, egui::Shape::Rect(rect)
                if (rect.stroke == RING || rect.stroke == RING_SHADOW)
                    && (rect.rect.min - around.min).length() < 0.6
                    && (rect.rect.max - around.max).length() < 0.6)
        };
        let drawn = bench.h.shapes.iter().map(|clipped| &clipped.shape);
        drawn.filter(|shape| is_guide(shape)).count()
    };
    let mut bench = Bench::new();
    bench.hold([10, 6], [20, 15]);
    bench.rest(1);
    assert_eq!(guides(&bench), 2);
    let to = bench.at([20, 15]);
    bench.release_at(to);
    assert_eq!(guides(&bench), 0);
}

#[test]
fn alt_click_still_picks_a_colour() {
    let mut bench = Bench::new();
    let at = bench.at([12, 9]);
    bench.h.modifiers = Modifiers::ALT;
    bench.press_at(at);
    bench.release_at(at);
    assert_eq!(bench.h.editor.studio.color, bench.start.pixel(12, 9));
    assert_image!(bench.image(), &bench.start);
    assert_eq!(bench.h.steps(), (0, false));
}

#[test]
fn a_window_of_1440_shows_every_option_of_formas() {
    let bench = Bench::new();
    for text in [
        "Retângulo",
        "Elipse",
        "Cheia",
        "Contorno",
        "Espessura",
        "Opacidade",
        "Só nas faces selecionadas",
    ] {
        assert!(bench.h.shows(text), "{text}: {:?}", bench.h.texts);
    }
    assert!(!bench.h.shows("Opções"), "{:?}", bench.h.texts);
    // The name of the colour, as the row of the brush.
    assert!(bench.says("#C81E3C"), "{:?}", bench.h.texts);
}

#[test]
fn u_chooses_formas_and_the_preferences_keep_its_options() {
    let mut bench = Bench::new();
    bench.h.editor.studio.tool = PaintTool::Brush;
    bench.h.key(Key::U, Modifiers::NONE);
    assert_eq!(bench.h.editor.studio.tool, PaintTool::Shapes);
    let kept = KeptOptions {
        shape: ShapeKind::Ellipse,
        outline: true,
        thickness: 5,
        ..Default::default()
    };
    bench.h.editor.studio.options.kept = kept;
    bench.rest(1);
    // Another scene starts the Studio over, with what the preferences keep.
    let scene = bench.h.editor.state.project.scenes[1].id.clone();
    bench.h.show_scene(scene);
    assert_eq!(bench.kept(), &kept);
    assert!(!bench.h.editor.state.images.has_dirty());
    assert_eq!(bench.h.steps(), (0, false), "no option is in the project");
}
