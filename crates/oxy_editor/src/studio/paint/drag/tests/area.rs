//! The area painting is held to, in the whole editor: what each tool paints with one marked, on
//! the texture and on the piece, and when the area stays or goes. The tests named after a row
//! follow the table of states the person approved (board 11 of the 0.7.3 prototype).
use super::gradient::{half, middle};
use super::*;
use crate::studio::paint::{
    LineAnchor,
    options::{self, FillMode},
};
use oxy_core::{command, document::UiElement, studio::paint::Fill};
use serde_json::json;

mod floating;
mod marking;
mod stamp;

/// What most tests mark. It crosses the faces of the cube and leaves out every edge of the image.
fn area() -> PixelBox {
    PixelBox::new([12, 9], [41, 33])
}

/// `painted` on the pixels of `area`, and `before` outside them.
fn cut(before: &PaintImage, painted: &PaintImage, area: PixelBox) -> PaintImage {
    let mut image = before.clone();
    for y in area.min()[1]..=area.max()[1] {
        for x in area.min()[0]..=area.max()[0] {
            image.set_pixel(x, y, painted.pixel(x, y));
        }
    }
    image
}

/// The box around the pixels two images differ in.
fn changed(before: &PaintImage, after: &PaintImage) -> Option<PixelBox> {
    let mut found: Option<PixelBox> = None;
    for y in 0..before.height {
        for x in 0..before.width {
            if before.pixel(x, y) != after.pixel(x, y) {
                let pixel = PixelBox::new([x, y], [x, y]);
                found = Some(found.map_or(pixel, |found| found.join(&pixel)));
            }
        }
    }
    found
}

impl Bench {
    fn tool(tool: PaintTool) -> Self {
        let mut bench = Self::new().with_gradient();
        bench.h.editor.studio.tool = tool;
        bench.rest(1);
        bench
    }
    fn mark(&mut self, area: PixelBox) {
        self.h.editor.mark_paint_area(area);
        self.rest(1);
        assert_eq!(self.marked(), Some(area));
    }
    /// The bench of a state: the brush, with the area marked.
    fn marked_bench() -> Self {
        let mut bench = Self::tool(PaintTool::Brush);
        bench.mark(area());
        bench
    }
    fn marked(&self) -> Option<PixelBox> {
        self.h.editor.studio.area.pixels()
    }
    fn stays(&mut self, what: &str) {
        self.rest(2);
        assert_eq!(self.marked(), Some(area()), "{what}");
    }
    fn goes(&mut self, what: &str) {
        self.rest(2);
        assert_eq!(self.marked(), None, "{what}");
    }
    fn click_at(&mut self, at: Pos2) {
        self.press_at(at);
        self.release_at(at);
    }
    /// The middle of the first text drawn that says this.
    fn text_at(&self, text: &str) -> Pos2 {
        fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(drawn) if drawn.galley.text() == text => {
                    Some(drawn.visual_bounding_rect().center())
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, text)),
                _ => None,
            }
        }
        let mut shapes = self.h.shapes.iter();
        let at = shapes.find_map(|clipped| find(&clipped.shape, text));
        at.unwrap_or_else(|| panic!("{text}: {:?}", self.h.texts))
    }
    fn click_text(&mut self, text: &str) {
        let at = self.text_at(text);
        self.click_at(at);
        self.rest(20);
    }
    fn agent_apply(&mut self, commands: serde_json::Value) {
        let params = json!({ "commands": commands });
        self.h.agent("apply", params).unwrap();
    }
    /// Nothing was painted: no pixel, no step, nothing to save.
    fn untouched(&self, what: &str) {
        assert_image!(self.image(), &self.start, "{what}");
        assert_eq!(self.h.steps(), (0, false), "{what}");
        assert!(!self.h.editor.state.images.has_dirty(), "{what}");
    }
    /// Runs `gesture` twice on benches `make` gives, without an area and with the one `pick`
    /// takes from the pixels it painted: inside the area the pixels are the same, outside it
    /// they are those of before, in one step.
    fn compare(
        what: &str,
        make: &dyn Fn() -> Bench,
        gesture: &dyn Fn(&mut Bench),
        pick: &dyn Fn(PixelBox) -> PixelBox,
    ) {
        let mut free = make();
        gesture(&mut free);
        let all = changed(&free.start, free.image());
        let area = pick(all.unwrap_or_else(|| panic!("{what} paints")));
        let expected = cut(&free.start, free.image(), area);
        assert!(expected != free.start, "{what}: nothing inside");
        assert!(&expected != free.image(), "{what}: nothing outside");
        let mut bench = make();
        bench.mark(area);
        let steps = bench.h.steps();
        gesture(&mut bench);
        assert_image!(bench.image(), &expected, "{what}");
        assert_eq!(bench.h.steps(), (steps.0 + 1, false), "{what}");
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start, "{what}: undone");
        assert_eq!(bench.marked(), Some(area), "{what}");
    }
}

/// The middle of the box, so a gesture goes in and out of it.
fn inner(all: PixelBox) -> PixelBox {
    let by = [all.width() / 4, all.height() / 4];
    PixelBox::new(
        [all.min()[0] + by[0], all.min()[1] + by[1]],
        [all.max()[0] - by[0], all.max()[1] - by[1]],
    )
}

#[test]
fn every_tool_on_the_texture_writes_only_inside_the_area() {
    let crossing: fn(&mut Bench) = |bench| bench.drag([3, 5], [60, 43]);
    let line: fn(&mut Bench) = |bench| {
        bench.h.editor.studio.line_anchor = Some(LineAnchor {
            texture: "um".into(),
            size: SIZE,
            pixel: [2.5, 21.5],
            hit: None,
        });
        let to = bench.at([61, 22]);
        bench.h.modifiers = Modifiers::SHIFT;
        bench.click_at(to);
        bench.h.modifiers = Modifiers::NONE;
    };
    for nearest in [true, false] {
        for (tool, what, gesture) in [
            (PaintTool::Brush, "brush", crossing),
            (PaintTool::Eraser, "eraser", crossing),
            (PaintTool::Shapes, "shape", crossing),
            (PaintTool::Gradient, "gradient", crossing),
            (PaintTool::Brush, "line", line),
        ] {
            let make = || {
                let mut bench = Bench::with(|project| {
                    let piece = project.scenes[0].entity_mut("Caixa").unwrap();
                    piece.material.nearest = nearest;
                })
                .with_gradient();
                bench.h.editor.studio.tool = tool;
                bench.h.editor.studio.options.softness = 0.5;
                bench.h.editor.studio.options.opacity = 0.7;
                bench
            };
            Bench::compare(what, &make, &gesture, &inner);
        }
        for (mode, at) in [
            (FillMode::Face, [5, 5]),
            (FillMode::Piece, [5, 5]),
            (FillMode::Color, [5, 5]),
        ] {
            let make = || {
                let mut bench = Bench::with(|project| {
                    let piece = project.scenes[0].entity_mut("Caixa").unwrap();
                    piece.material.nearest = nearest;
                });
                bench.h.editor.studio.tool = PaintTool::Fill;
                bench.h.editor.studio.options.fill = mode;
                bench.h.editor.studio.options.tolerance = 255;
                bench
            };
            let click = move |bench: &mut Bench| {
                let at = bench.at(at);
                bench.click_at(at);
            };
            // The click itself may be outside: only the pixels it writes are held.
            Bench::compare(mode.short(), &make, &click, &inner);
        }
    }
}

#[test]
fn every_tool_on_the_piece_writes_only_inside_the_area() {
    let drag: fn(&mut Bench) = |bench| {
        let at = bench.on_piece();
        bench.press_at(at);
        for by in 1..6 {
            bench.move_at(at + vec2(8., 8.) * by as f32);
        }
        bench.release_at(at + vec2(40., 40.));
    };
    let click: fn(&mut Bench) = |bench| {
        let at = bench.on_piece();
        bench.click_at(at);
    };
    let cases = [
        (PaintTool::Brush, FillMode::Connected, drag),
        (PaintTool::Eraser, FillMode::Connected, drag),
        (PaintTool::Fill, FillMode::Connected, click),
        (PaintTool::Fill, FillMode::Face, click),
        (PaintTool::Fill, FillMode::Piece, click),
        (PaintTool::Fill, FillMode::Color, click),
    ];
    for nearest in [true, false] {
        for (tool, fill, gesture) in cases {
            let make = || {
                let mut bench = Bench::with(|project| {
                    let piece = project.scenes[0].entity_mut("Caixa").unwrap();
                    piece.material.nearest = nearest;
                });
                bench.h.editor.studio.tool = tool;
                bench.h.editor.studio.options.fill = fill;
                // Every pixel is alike: the neighbours are the whole image.
                bench.h.editor.studio.options.tolerance = 255;
                bench
            };
            // Over the neighbours the area keeps the pixel under the click.
            let pick = |all: PixelBox| {
                if tool == PaintTool::Fill && fill == FillMode::Connected {
                    let mut bench = make();
                    bench.on_piece();
                    let uv = bench.h.editor.studio.hover_uv.unwrap();
                    let [x, y] = bench.image().uv_pixel(uv);
                    return PixelBox::new([x.saturating_sub(5), y.saturating_sub(4)], [x + 3, y]);
                }
                inner(all)
            };
            let what = format!("{tool:?} {} {nearest}", fill.short());
            Bench::compare(&what, &make, &gesture, &pick);
        }
    }
}

#[test]
fn a_stroke_goes_in_and_out_of_the_area_and_is_one_step() {
    let there_and_back = |bench: &mut Bench| {
        let path = [[2, 20], [25, 20], [60, 20], [60, 28], [30, 28], [3, 28]];
        let points = path.map(|pixel| bench.at(pixel));
        bench.press_at(points[0]);
        for at in &points[1..] {
            bench.move_at(*at);
        }
        bench.release_at(points[5]);
    };
    let make = || {
        let mut bench = Bench::tool(PaintTool::Brush);
        bench.h.editor.studio.options.radius = 2.;
        bench
    };
    Bench::compare("there and back", &make, &there_and_back, &|_| area());
    // The clip is made once for all of it, and the next stroke uses it again.
    let mut bench = make();
    bench.mark(area());
    there_and_back(&mut bench);
    there_and_back(&mut bench);
    assert_eq!(bench.h.editor.studio.area.builds, 1);
    bench.mark(PixelBox::new([0, 0], [20, 47]));
    there_and_back(&mut bench);
    assert_eq!(bench.h.editor.studio.area.builds, 2);
}

#[test]
fn a_line_drawn_from_outside_the_area_paints_what_it_crosses() {
    let mut bench = Bench::marked_bench();
    let (from, to) = (bench.at([3, 20]), bench.at([60, 20]));
    bench.h.editor.studio.options.radius = 2.;
    bench.click_at(from);
    bench.untouched("a click outside");
    bench.h.modifiers = Modifiers::SHIFT;
    bench.click_at(to);
    bench.h.modifiers = Modifiers::NONE;
    let mut expected = bench.start.clone();
    let brush = bench.h.editor.studio.options.brush();
    let clip = area().mask(SIZE).unwrap();
    expected
        .line([3, 20], [60, 20], &brush, COLOR, Some(&clip))
        .unwrap();
    assert!(expected != bench.start);
    assert_image!(bench.image(), &expected);
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn a_shape_is_cut_by_the_area_and_not_squeezed_into_it() {
    for shape in [ShapeKind::Rect, ShapeKind::Ellipse] {
        let mut bench = Bench::tool(PaintTool::Shapes);
        bench.mark(area());
        bench.h.editor.studio.options.kept = KeptOptions {
            shape,
            outline: true,
            thickness: 4,
            ..Default::default()
        };
        bench.hold([5, 12], [36, 44]);
        let whole = bench.drawn(PixelBox::new([5, 12], [36, 44]));
        let expected = cut(&bench.start, &whole, area());
        assert!(expected != bench.start && expected != whole);
        // The preview is cut too.
        assert_image!(bench.image(), &expected, "{shape:?}");
        let to = bench.at([36, 44]);
        bench.release_at(to);
        assert_image!(bench.image(), &expected, "{shape:?}");
        assert_eq!(bench.h.steps(), (1, false));
    }
}

#[test]
fn the_area_adds_to_the_selected_faces_and_to_onde() {
    // Gradiente: its face, the whole piece, and the selected faces, each crossed with the area.
    for nearest in [true, false] {
        let mut bench = Bench::gradient_with(|project| {
            let piece = project.scenes[0].entity_mut("Caixa").unwrap();
            piece.material.nearest = nearest;
        });
        let second = bench.h.editor.studio.second;
        let faces = bench.faces();
        bench.mark(area());
        let within = area().mask(SIZE).unwrap();
        let first = bench.mask(&faces[..1]);
        // It starts on the face, outside the area, and the colours run from there.
        let [left, top, ..] = first.bounds().unwrap();
        let ends = [[left, top].map(|at| i64::from(at) + 1), [50, 40]];
        assert!(!area().contains(left + 1, top + 1));
        for (locked, whole_piece, faces_of) in [
            (false, false, &faces[..1]),
            (false, true, &faces[..]),
            (true, false, &faces[3..5]),
            (true, true, &faces[3..5]),
        ] {
            let selected = if locked { faces_of.to_vec() } else { vec![] };
            bench.h.editor.select_mesh_faces(selected);
            bench.h.editor.studio.options.face_lock = locked;
            bench.kept_mut().whole_piece = whole_piece;
            let mut mask = if whole_piece && !locked {
                piece_mask(&bench.h.editor.model_source().unwrap(), SIZE).unwrap()
            } else {
                bench.mask(faces_of)
            };
            let before = mask.count();
            mask.intersect(&within).unwrap();
            assert!(mask.count() > 0 && mask.count() < before);
            bench.drag(ends[0], ends[1]);
            let expected = bench.laid(&bench.start, ends, [COLOR, second], &mask);
            assert_image!(bench.image(), &expected, "{nearest} {locked} {whole_piece}");
            assert_eq!(bench.h.steps(), (1, false));
            bench.command(Key::Z);
        }
        // The others, with the lock.
        bench.h.editor.select_mesh_faces(faces[3..5].to_vec());
        bench.h.editor.studio.options.face_lock = true;
        let mut both = bench.mask(&faces[3..5]);
        both.intersect(&within).unwrap();
        let filled = {
            let mut image = bench.start.clone();
            image.fill_mask(&both, COLOR).unwrap();
            image
        };
        bench.h.editor.studio.tool = PaintTool::Shapes;
        bench.drag([0, 0], [63, 47]);
        assert_image!(bench.image(), &filled, "Formas {nearest}");
        bench.command(Key::Z);
        bench.h.editor.studio.tool = PaintTool::Fill;
        bench.h.editor.studio.options.fill = FillMode::Piece;
        let at = bench.at([1, 1]);
        bench.click_at(at);
        assert_image!(bench.image(), &filled, "Preencher {nearest}");
        bench.command(Key::Z);
        bench.h.editor.studio.tool = PaintTool::Brush;
        bench.h.editor.studio.options.radius = 64.;
        bench.click_at(at);
        assert_image!(bench.image(), &filled, "Pincel {nearest}");
        assert_eq!(bench.h.steps(), (1, false));
    }
}

#[test]
fn the_area_is_a_wall_to_the_neighbours_of_a_fill() {
    let flat = [9, 9, 9, 255];
    let wall = [200, 200, 200, 255];
    let mut bench = Bench::tool(PaintTool::Fill);
    // Two halves of the area joined only around its edge, through pixels outside it.
    let mut image = PaintImage::new(SIZE[0], SIZE[1], flat).unwrap();
    for y in 9..=33 {
        image.set_pixel(25, y, wall);
    }
    *bench.h.editor.state.images.get_mut("um").unwrap() = image.clone();
    bench.h.editor.refresh_texture("um");
    bench.rest(2);
    bench.start = image;
    bench.h.editor.studio.options.fill = FillMode::Connected;
    bench.mark(area());
    let steps = bench.h.steps().0;
    let fill = |bench: &mut Bench, at: [i64; 2]| {
        let at = bench.at(at);
        bench.click_at(at);
    };
    fill(&mut bench, [15, 20]);
    let mut left = bench.start.clone();
    let half = PixelBox::new([12, 9], [24, 33]);
    left.fill_mask(&half.mask(SIZE).unwrap(), COLOR).unwrap();
    assert_image!(bench.image(), &left);
    assert_eq!(bench.h.steps(), (steps + 1, false));
    // The core with the same clip.
    let mut core = bench.start.clone();
    let clip = area().mask(SIZE).unwrap();
    let click = Fill {
        mode: FillMode::Connected,
        at: [15, 20],
        face: None,
        color: COLOR,
        tolerance: bench.h.editor.studio.options.tolerance,
        nearest: true,
        mesh: None,
        lock: Some(&clip),
    };
    click.apply(&mut core).unwrap();
    assert_image!(bench.image(), &core);
    // A start outside paints nothing, not even the same colour inside.
    fill(&mut bench, [50, 40]);
    assert_image!(bench.image(), &left);
    assert_eq!(bench.h.steps(), (steps + 1, false));
}

#[test]
fn nothing_painted_leaves_no_step() {
    for (tool, fill) in [
        (PaintTool::Brush, FillMode::Connected),
        (PaintTool::Eraser, FillMode::Connected),
        (PaintTool::Shapes, FillMode::Connected),
        (PaintTool::Gradient, FillMode::Connected),
        (PaintTool::Fill, FillMode::Connected),
        (PaintTool::Fill, FillMode::Face),
        (PaintTool::Fill, FillMode::Piece),
    ] {
        // The piece shows the left half of the image, and the area is in the other.
        let mut bench = Bench::gradient_with(|project| half(project, "Caixa", 0., true));
        bench.mark(PixelBox::new([50, 30], [60, 40]));
        bench.h.editor.studio.tool = tool;
        bench.h.editor.studio.options.fill = fill;
        bench.h.editor.studio.options.radius = 3.;
        let messages = bench.h.editor.console.messages.len();
        bench.drag([4, 4], [25, 20]);
        let what = format!("{tool:?} {}", fill.short());
        bench.untouched(&what);
        assert_eq!(bench.h.editor.console.messages.len(), messages, "{what}");
        if tool.strokes() || tool == PaintTool::Fill {
            let at = bench.on_piece();
            bench.click_at(at);
            bench.untouched(&format!("{what} on the piece"));
        }
    }
}

#[test]
fn an_image_of_the_interface_is_held_to_the_area() {
    for tool in [PaintTool::Brush, PaintTool::Shapes, PaintTool::Gradient] {
        let make = || {
            let mut bench = Bench::gradient_with(|project| {
                let mut image = Entity::new("Retrato", None);
                image.id = "Retrato".into();
                image.ui = Some(UiElement {
                    texture: Some("um".into()),
                    ..Default::default()
                });
                project.scenes[0].entities.push(image);
            });
            bench.h.editor.select(Some("Retrato".into()));
            bench.h.editor.studio.shared_edit = Some("um".into());
            bench.h.editor.studio.tool = tool;
            bench.rest(3);
            bench
        };
        let drag = |bench: &mut Bench| bench.drag([4, 4], [58, 42]);
        Bench::compare(&format!("{tool:?}"), &make, &drag, &inner);
    }
}

#[test]
fn the_dropper_reads_and_the_faces_are_selected_outside_the_area() {
    let mut bench = Bench::marked_bench();
    let outside = bench.at([5, 5]);
    for (tool, modifiers) in [
        (PaintTool::Sample, Modifiers::NONE),
        (PaintTool::Brush, Modifiers::ALT),
    ] {
        bench.h.editor.studio.color = COLOR;
        bench.h.editor.studio.tool = tool;
        bench.h.modifiers = modifiers;
        bench.click_at(outside);
        bench.h.modifiers = Modifiers::NONE;
        assert_eq!(bench.h.editor.qa_brush_color(), bench.start.pixel(5, 5));
    }
    bench.h.editor.studio.tool = PaintTool::Select;
    bench.click_at(outside);
    assert_eq!(bench.h.editor.mesh_components().ids.len(), 1);
    bench.untouched("no pixel");
    bench.stays("the dropper and the faces");
}

#[test]
fn the_status_line_says_the_painting_is_held_to_the_area() {
    let mut bench = Bench::marked_bench();
    bench.h.editor.studio.options.radius = 4.;
    bench.rest(1);
    assert!(bench.h.shows("Pincel · raio 4 px · na área"));
    let faces = bench.faces();
    bench.h.editor.select_mesh_faces(faces[..1].to_vec());
    bench.h.editor.studio.options.face_lock = true;
    bench.rest(1);
    let both = "Pincel · raio 4 px · nas faces selecionadas · na área";
    assert!(bench.h.shows(both), "{:?}", bench.h.texts);
    // What changes no pixel says nothing of it.
    for (tool, title) in [
        (PaintTool::Sample, "Conta-gotas ativo"),
        (PaintTool::Select, "Seleção de faces"),
    ] {
        bench.h.editor.studio.tool = tool;
        bench.rest(1);
        assert!(bench.h.shows(title), "{:?}", bench.h.texts);
    }
    // On the piece, where Formas and Gradiente do not draw, it is told too.
    bench.on_piece();
    for (tool, title) in [
        (PaintTool::Shapes, "Formas · retângulo"),
        (PaintTool::Gradient, "Gradiente · até a segunda cor"),
    ] {
        bench.h.editor.studio.tool = tool;
        bench.rest(1);
        let with_area = format!("{title} · na área");
        assert!(bench.h.shows(&with_area), "{:?}", bench.h.texts);
        assert!(bench.h.shows(ON_PIECE), "{:?}", bench.h.texts);
        bench.h.editor.drop_paint_area();
        bench.rest(1);
        assert!(bench.h.shows(title) && bench.h.shows(ON_PIECE));
        bench.mark(area());
    }
    // While dragging the title stays short: what to do next has to fit.
    bench.h.editor.studio.tool = PaintTool::Shapes;
    bench.hold([15, 15], [20, 20]);
    bench.rest(1);
    assert!(bench.h.shows("Formas · retângulo · 6 × 6 px") && bench.h.shows(DRAGGING));
}

#[test]
fn on_the_piece_the_area_is_told_only_where_the_hint_still_fits() {
    let (mut told, mut left_out) = (0, 0);
    for width in [1000., 1150., 1300., 1440.] {
        let mut bench = Bench::sized(vec2(width, 600.), |_| {}).with_gradient();
        bench.on_piece();
        for tool in [PaintTool::Shapes, PaintTool::Gradient] {
            for long in [false, true] {
                let studio = &mut bench.h.editor.studio;
                studio.tool = tool;
                let kept = &mut studio.options.kept;
                (kept.outline, kept.thickness) = (long, 64);
                (kept.banded, kept.bands) = (long, 256);
                let title = options::drag_name(tool, kept);
                let with_area = format!("{title} · na área");
                bench.h.editor.drop_paint_area();
                bench.rest(1);
                let before = [bench.h.shows(&title), bench.h.shows(ON_PIECE)];
                bench.mark(area());
                let what = format!("{width} {title}: {:?}", bench.h.texts);
                let noted = bench.h.shows(&with_area);
                // The note costs neither the line nor the hint.
                let after = [noted || bench.h.shows(&title), bench.h.shows(ON_PIECE)];
                assert_eq!(after, before, "{what}");
                assert!(!noted || after[1], "{what}");
                told += usize::from(noted);
                left_out += usize::from(after[1] && !noted);
            }
        }
    }
    assert!(told > 0 && left_out > 0, "{told} told, {left_out} left out");
}

#[test]
fn a_narrow_window_shows_a_title_with_the_area_wherever_it_did_without() {
    let mut shorter = 0;
    for width in [920., 1000., 1150., 1440.] {
        let mut bench = Bench::sized(vec2(width, 600.), |_| {}).with_gradient();
        let faces = bench.faces();
        bench.h.editor.select_mesh_faces(faces[..1].to_vec());
        for tool in [
            PaintTool::Brush,
            PaintTool::Eraser,
            PaintTool::Stamp,
            PaintTool::Fill,
            PaintTool::Gradient,
            PaintTool::Shapes,
        ] {
            for locked in [false, true] {
                for opacity in [1., 0.6] {
                    let studio = &mut bench.h.editor.studio;
                    studio.tool = tool;
                    studio.options.face_lock = locked;
                    studio.options.opacity = opacity;
                    studio.options.kept.banded = true;
                    let name = match tool {
                        PaintTool::Brush => "Pincel",
                        PaintTool::Eraser => "Borracha",
                        PaintTool::Stamp => "Carimbo",
                        PaintTool::Fill => "Preencher",
                        PaintTool::Gradient => "Gradiente",
                        _ => "Formas",
                    };
                    let title = |bench: &Bench| {
                        let start = format!("{name} · ");
                        let mut texts = bench.h.texts.iter();
                        texts.find(|text| text.starts_with(&start)).cloned()
                    };
                    bench.h.editor.drop_paint_area();
                    bench.rest(1);
                    let without = title(&bench);
                    bench.mark(area());
                    let with = title(&bench);
                    let what = format!("{width} {without:?}");
                    if let Some(without) = &without {
                        let with = with.expect(&what);
                        assert!(with.ends_with(" · na área") || with == *without, "{what}");
                        assert_eq!(locked, with.contains("nas faces"), "{what}");
                        shorter += usize::from(with != format!("{without} · na área"));
                    }
                }
            }
        }
        // As the window opens, the area is told with the brush.
        let studio = &mut bench.h.editor.studio;
        (studio.tool, studio.options) = (PaintTool::Brush, Default::default());
        bench.rest(1);
        assert!(bench.h.shows("Pincel · raio 7 px · na área"), "{width}");
    }
    assert!(shorter > 0, "some line is too short for the whole title");
}

#[test]
fn marking_and_dropping_the_area_is_nothing_to_undo_or_to_save() {
    let mut bench = Bench::marked_bench();
    bench.untouched("marked");
    bench.mark(PixelBox::new([1, 1], [1, 1]));
    bench.h.editor.drop_paint_area();
    bench.rest(2);
    bench.untouched("dropped");
    bench.h.close = true;
    bench.rest(1);
    assert!(bench.h.closes(), "nothing to save");
}

/// The size of the texture "um" changed as Tamanho da textura does, stretching it.
fn resize(bench: &mut Bench) {
    bench.h.editor.open_texture_size();
    bench.h.editor.studio.resize.as_mut().unwrap().size = [32, 24];
    bench.rest(2);
    bench.click_text("Aplicar");
    assert_eq!(bench.image().size(), [32, 24]);
}

/// "Outra" shows the texture "um" too.
fn shared() -> Bench {
    let mut bench = Bench::with(|project| {
        let other = project.scenes[0].entity_mut("Outra").unwrap();
        other.material.texture = Some("um".into());
    });
    bench.h.editor.studio.shared_edit = Some("um".into());
    bench.mark(area());
    bench
}

#[test]
fn row_08_an_undo_keeps_the_area_unless_the_size_changes() {
    let mut bench = Bench::marked_bench();
    bench.drag([15, 15], [30, 25]);
    assert_eq!(bench.h.steps(), (1, false));
    bench.command(Key::Z);
    bench.stays("undo");
    bench.command(Key::Y);
    bench.stays("redo");
    resize(&mut bench);
    let small = PixelBox::new([2, 2], [9, 9]);
    bench.mark(small);
    bench.command(Key::Z);
    bench.goes("an undo of the size");
    bench.mark(area());
    bench.command(Key::Y);
    bench.goes("a redo of the size");
}

#[test]
fn row_15_looking_around_keeps_the_area() {
    let mut bench = Bench::marked_bench();
    let canvas = bench.h.control(panel::CANVAS).unwrap();
    bench.h.editor.studio.view.step(canvas, SIZE, true);
    bench
        .h
        .editor
        .studio
        .view
        .pan(canvas, SIZE, vec2(-30., 10.));
    bench.stays("zoom and pan");
    bench.h.editor.studio.show_uv = false;
    bench.stays("Ilhas UV");
    let at = bench.at([20, 20]);
    bench.h.modifiers = Modifiers::ALT;
    bench.click_at(at);
    bench.h.modifiers = Modifiers::NONE;
    bench.stays("Alt+click");
    bench.untouched("looking around");
}

#[test]
fn row_16_the_faces_and_their_lock_keep_the_area() {
    let mut bench = Bench::marked_bench();
    let faces = bench.faces();
    for (lock, selected) in [(true, 0), (true, 2), (true, 5), (false, 5)] {
        bench.h.editor.studio.options.face_lock = lock;
        bench.h.editor.select_mesh_faces(faces[..selected].to_vec());
        bench.stays("the faces");
    }
}

#[test]
fn row_17_painting_with_any_tool_keeps_the_area() {
    let mut bench = Bench::marked_bench();
    for tool in [
        PaintTool::Brush,
        PaintTool::Eraser,
        PaintTool::Fill,
        PaintTool::Gradient,
        PaintTool::Shapes,
    ] {
        bench.h.editor.studio.tool = tool;
        bench.drag([15, 15], [30, 25]);
        let at = bench.on_piece();
        bench.click_at(at);
        bench.stays("painting");
    }
    assert!(bench.h.steps().0 >= 5);
}

#[test]
fn row_19_the_other_tabs_of_the_studio_keep_the_area() {
    let mut bench = Bench::marked_bench();
    for tab in [StudioTab::Model, StudioTab::Uv, StudioTab::Animation] {
        bench.h.editor.studio.tab = tab;
        bench.stays("the tab");
        bench.h.editor.studio.tab = StudioTab::Paint;
        bench.stays("back");
    }
}

#[test]
fn row_20_moving_islands_with_the_painting_keeps_the_area() {
    let mut bench = Bench::marked_bench();
    let faces = bench.faces();
    bench.h.editor.studio.tab = StudioTab::Uv;
    bench.h.editor.select_mesh_faces(faces[..1].to_vec());
    bench.rest(2);
    bench.h.editor.uv_nudge([1, 1]);
    let messages = &bench.h.editor.console.messages;
    assert!(bench.image() != &bench.start, "{messages:?}");
    bench.stays("the painting moved");
}

#[test]
fn row_21_cena_and_logica_keep_the_area() {
    let mut bench = Bench::marked_bench();
    for tab in [Tab::Scene, Tab::Logic] {
        bench.h.editor.set_tab(tab);
        bench.stays("the mode");
    }
    // There the image may leave the memory; it is read again, the same, on the way back.
    let budget = bench.h.editor.state.images.budget_bytes();
    bench.h.editor.state.images.set_budget(0);
    bench.h.editor.state.images.evict_clean();
    assert!(!bench.h.editor.state.images.contains_key("um"));
    bench.stays("an image out of the memory");
    bench.h.editor.state.images.set_budget(budget);
    bench.h.editor.set_tab(Tab::Studio);
    bench.stays("back");
    assert_image!(bench.image(), &bench.start);
}

#[test]
fn row_22_a_test_of_the_game_keeps_the_area() {
    for driver in [Driver::Person, Driver::Agent] {
        let mut bench = Bench::marked_bench();
        let scene = bench.h.editor.scene_id.clone();
        bench.h.editor.start_with(&scene, driver).unwrap();
        bench.stays("the test");
        bench.h.stop_test();
        bench.stays("after the test");
    }
}

#[test]
fn row_23_another_scene_drops_the_area() {
    let mut bench = Bench::marked_bench();
    let first = bench.h.editor.scene_id.clone();
    let scene = bench.h.editor.state.project.scenes[1].id.clone();
    bench.h.show_scene(scene);
    bench.goes("another scene");
    bench.h.show_scene(first);
    bench.h.editor.select(Some("Caixa".into()));
    bench.goes("back");
}

#[test]
fn row_24_another_piece_with_the_same_texture_keeps_the_area() {
    let mut bench = shared();
    bench.h.editor.select(Some("Outra".into()));
    bench.stays("the same texture");
}

#[test]
fn row_25_a_shared_texture_that_waits_keeps_the_area_and_paints_nothing() {
    let mut bench = shared();
    bench.h.editor.select(Some("Outra".into()));
    bench.h.editor.studio.tool = PaintTool::Brush;
    bench.rest(2);
    assert!(bench.h.shows("Pintura pausada"));
    bench.drag([15, 15], [30, 25]);
    bench.untouched("it waits");
    bench.stays("it waits");
}

impl Bench {
    /// A click with these keys, on the texture or on the piece, takes the colour there and
    /// changes nothing else.
    fn picks_a_colour(&mut self, modifiers: Modifiers, on_piece: bool) {
        let (at, [x, y]) = if on_piece {
            let at = self.on_piece();
            let uv = self.h.editor.studio.hover_uv.unwrap();
            (at, self.image().uv_pixel(uv))
        } else {
            (self.at([50, 40]), [50, 40])
        };
        self.h.modifiers = modifiers;
        self.click_at(at);
        self.h.modifiers = Modifiers::NONE;
        self.rest(1);
        let picked = self.image().pixel(x, y);
        assert_ne!(picked, COLOR);
        assert_eq!(self.h.editor.qa_brush_color(), picked, "{on_piece}");
        self.untouched("picking a colour");
    }
}

#[test]
fn a_colour_is_picked_from_a_shared_texture_that_waits() {
    for (tool, modifiers) in [
        (PaintTool::Sample, Modifiers::NONE),
        (PaintTool::Brush, Modifiers::ALT),
        (PaintTool::Select, Modifiers::ALT),
    ] {
        for on_piece in [false, true] {
            let mut bench = Bench::with(|project| {
                let other = project.scenes[0].entity_mut("Outra").unwrap();
                other.material.texture = Some("um".into());
            });
            bench.h.editor.studio.tool = tool;
            bench.rest(2);
            bench.picks_a_colour(modifiers, on_piece);
            assert!(bench.h.shows("Pintura pausada"), "{tool:?}");
            assert_eq!(bench.h.editor.studio.shared_edit, None, "{tool:?}");
            assert!(!bench.h.unsaved(), "{tool:?}");
        }
    }
}

#[test]
fn alt_click_with_selecionar_faces_picks_a_colour_and_keeps_the_faces() {
    for on_piece in [false, true] {
        let mut bench = Bench::tool(PaintTool::Select);
        let faces = bench.faces()[..3].to_vec();
        bench.h.editor.select_mesh_faces(faces.clone());
        bench.rest(1);
        bench.picks_a_colour(Modifiers::ALT, on_piece);
        assert_eq!(bench.h.editor.mesh_components().ids, faces);
        // Without Alt the click selects, and paints nothing.
        let at = if on_piece {
            bench.on_piece()
        } else {
            bench.at([5, 5])
        };
        let color = bench.h.editor.qa_brush_color();
        bench.click_at(at);
        assert_eq!(bench.h.editor.mesh_components().ids.len(), 1);
        assert_eq!(bench.h.editor.qa_brush_color(), color);
        bench.untouched("selecting");
    }
}

#[test]
fn row_26_another_texture_or_none_drops_the_area() {
    let others: [(&str, Change); 3] = [
        ("another texture", |b| {
            b.h.editor.select(Some("Outra".into()))
        }),
        ("no texture", |b| {
            let piece = b.h.editor.scene_mut().entity_mut("Caixa").unwrap();
            piece.material.texture = None;
        }),
        ("nothing selected", |b| b.h.editor.select(None)),
    ];
    let places: [(&str, Change); 4] = [
        ("Pintura", |_| {}),
        ("Modelagem", |b| b.h.editor.studio.tab = StudioTab::Model),
        ("Lógica", |b| b.h.editor.set_tab(Tab::Logic)),
        ("a test", |b| {
            let scene = b.h.editor.scene_id.clone();
            b.h.editor.start_with(&scene, Driver::Agent).unwrap();
        }),
    ];
    // In any tab, and no going back to the piece brings it back.
    for (what, change) in others {
        for (place, go) in places {
            let mut bench = Bench::marked_bench();
            go(&mut bench);
            bench.stays(place);
            change(&mut bench);
            bench.rest(1);
            let piece = bench.h.editor.scene_mut().entity_mut("Caixa").unwrap();
            piece.material.texture = Some("um".into());
            bench.h.editor.select(Some("Caixa".into()));
            bench.goes(&format!("{what}, {place}"));
        }
    }
}

#[test]
fn rows_27_and_28_the_size_drops_the_area_once_applied() {
    let mut bench = Bench::marked_bench();
    bench.h.editor.open_texture_size();
    bench.stays("the dialog");
    bench.click_text("Cancelar");
    bench.stays("cancelled");
    resize(&mut bench);
    bench.goes("another size");
}

#[test]
fn row_29_another_image_drops_the_area_whatever_its_id_and_size() {
    // Each of them at once, before any frame looks at the piece.
    let changes: [(&str, Change); 4] = [
        ("a new texture", |b| b.h.editor.create_texture(256)),
        ("an independent copy", |b| b.h.editor.copy_texture("um")),
        ("an import, or a replacement", |b| {
            let file = b.root.join("fora.png");
            pattern().save(&file).unwrap();
            let sources = [(file, AssetKind::Texture)];
            assert_eq!(b.h.editor.import_files(&sources, "", true).len(), 1);
        }),
        ("another file for the same texture", |b| {
            let file = b.root.join("Imagens/nova.png");
            pattern().save(&file).unwrap();
            b.h.relink("um", "Imagens/nova.png");
            let asset = b.h.editor.state.project.asset("um").unwrap();
            assert_eq!(asset.path, "Imagens/nova.png");
            assert_eq!(b.image().size(), SIZE);
        }),
    ];
    for (what, change) in changes {
        let mut bench = Bench::marked_bench();
        change(&mut bench);
        assert_eq!(bench.marked(), None, "{what}");
        bench.goes(what);
    }
    // Remover textura, in the Textura menu.
    let mut bench = Bench::marked_bench();
    bench.click("Textura");
    bench.click_text("Remover textura");
    let piece = bench.h.editor.scene().entity("Caixa").unwrap();
    assert_eq!(piece.material.texture, None);
    bench.goes("no texture");
    // An image imported beside it, and a file for another texture, are no business of it.
    let mut bench = Bench::marked_bench();
    let file = bench.root.join("fora.png");
    pattern().save(&file).unwrap();
    let sources = [(file, AssetKind::Texture)];
    bench.h.editor.import_files(&sources, "", false);
    bench.stays("an import to the Library");
    let file = bench.root.join("Imagens/nova.png");
    pattern().save(&file).unwrap();
    bench.h.relink("dois", "Imagens/nova.png");
    bench.stays("a file for another texture");
}

#[test]
fn row_31_saving_keeps_the_area_and_writes_the_painting() {
    let mut bench = Bench::marked_bench();
    bench.drag([2, 20], [60, 20]);
    let painted = bench.image().clone();
    bench.command(Key::S);
    bench.stays("Ctrl+S");
    let file = bench.root.join("Imagens/um.png");
    assert_image!(PaintImage::load(&file).unwrap(), painted);
    assert!(bench.h.editor.save_from("Agente: "));
    bench.stays("an agent's save");
}

#[test]
fn row_32_leaving_the_project_drops_the_area() {
    let mut bench = Bench::marked_bench();
    bench.h.go_home();
    bench.goes("Início");
    let mut bench = Bench::marked_bench();
    let path = bench.root.join(persistence::PROJECT_FILE);
    bench.h.editor.lock = None;
    bench.h.editor.open(path);
    bench.h.editor.select(Some("Caixa".into()));
    bench.goes("the project opened again");
}

#[test]
fn row_33_an_agent_paints_past_the_area_and_drops_it_only_with_the_size() {
    let mut bench = Bench::marked_bench();
    let paint = json!([{"op": "paint", "entity": "Caixa", "steps": [
        {"type": "rect", "from": [0, 0], "to": [63, 47], "color": "#C81E3C"}
    ]}]);
    // The same commands with no editor around them.
    let mut project = bench.h.editor.state.project.clone();
    let mut images = bench.h.editor.state.images.clone();
    let scene = bench.h.editor.scene_id.clone();
    let commands = command::parse(&paint).unwrap();
    let none = Default::default();
    command::apply_and_report_live(&mut project, &mut images, &scene, &commands, &none).unwrap();
    bench.agent_apply(paint);
    assert_image!(bench.image(), images.get("um").unwrap());
    assert_eq!(bench.image().pixel(0, 0), COLOR);
    bench.stays("an agent's painting");
    bench.h.agent("undo", json!({})).unwrap();
    bench.stays("an agent's undo");
    let resize = |size: [u32; 2]| json!([{"op": "texture", "entity": "Caixa", "edit": {"type": "resize", "size": size}}]);
    // Back to the size it had before the next frame: the area is gone all the same.
    bench.agent_apply(resize([32, 24]));
    bench.agent_apply(resize(SIZE));
    assert_eq!(bench.image().size(), SIZE);
    bench.goes("an agent's size");
}

#[test]
fn a_file_changed_outside_keeps_the_area_unless_its_size_is_another() {
    let mut bench = Bench::marked_bench();
    for (size, stays) in [(SIZE, true), ([32, 24], false)] {
        let outside = PaintImage::new(size[0], size[1], [9, 9, 9, 255]).unwrap();
        outside.save(&bench.root.join("Imagens/um.png")).unwrap();
        bench.h.key(Key::F5, Modifiers::NONE);
        bench.rest(2);
        let messages = &bench.h.editor.console.messages;
        assert!(bench.image() == &outside, "{messages:?}");
        assert_eq!(bench.marked(), stays.then(area), "{size:?}");
    }
}

#[test]
fn row_34_an_agent_that_works_elsewhere_keeps_the_area() {
    let mut bench = Bench::marked_bench();
    bench.agent_apply(json!([{"op": "rename_project", "name": "Do agente"}]));
    bench.agent_apply(json!([{"op": "paint", "entity": "Outra", "steps": [
        {"type": "fill", "at": [0, 0], "color": "#000000"}
    ]}]));
    bench.agent_apply(json!([{"op": "delete_entities", "ids": ["Outra"]}]));
    bench.stays("elsewhere");
}

#[test]
fn row_35_an_agent_that_selects_or_deletes_the_piece() {
    let mut bench = shared();
    bench
        .h
        .agent("select", json!({ "ids": ["Outra"] }))
        .unwrap();
    bench.stays("a piece with the same texture");
    bench.agent_apply(json!([{"op": "delete_entities", "ids": ["Outra"]}]));
    bench.goes("the piece deleted");
    // To another texture and back, in one frame.
    let mut bench = Bench::marked_bench();
    for id in ["Outra", "Caixa"] {
        bench.h.agent("select", json!({ "ids": [id] })).unwrap();
    }
    bench.goes("a piece with another texture");
}

#[test]
fn row_36_a_texture_that_leaves_the_project_drops_the_area() {
    let mut bench = Bench::marked_bench();
    // The piece still names it, as one whose file someone took out of the project by hand.
    let assets = &mut bench.h.editor.state.project.assets;
    assets.retain(|asset| asset.id != "um");
    bench.h.editor.follow_paint_area();
    assert_eq!(bench.marked(), None);
}

#[test]
fn rows_37_and_38_an_agent_that_looks_keeps_the_area() {
    let mut bench = Bench::marked_bench();
    bench.drag([2, 20], [60, 20]);
    let steps = bench.h.steps();
    // There is no picture to read without a GPU; asking for one is what counts here.
    let _ = bench.h.agent("screenshot", json!({}));
    bench.stays("a capture");
    let read = json!({"what": "texture", "entity": "Caixa"});
    bench.h.agent("studio", read).unwrap();
    bench
        .h
        .agent("document", json!({"textures": "dirty"}))
        .unwrap();
    bench.stays("a reading");
    assert_eq!(bench.h.steps(), steps);
}

#[test]
fn a_gradient_that_starts_on_a_face_out_of_the_area_begins_nothing() {
    let mut bench = Bench::gradient();
    let faces = bench.faces();
    let (first, last) = (bench.mask(&faces[..1]), bench.mask(&faces[5..]));
    let [left, top, right, bottom] = last.bounds().unwrap();
    bench.mark(PixelBox::new([left + 1, top + 1], [right - 1, bottom - 1]));
    let from = middle(&first);
    bench.hold(from, middle(&last));
    assert!(!bench.dragging());
    bench.given_up("no pixel to paint");
}
