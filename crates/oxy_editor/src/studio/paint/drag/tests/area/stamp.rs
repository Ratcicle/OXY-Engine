//! The Carimbo in the whole editor, with the events of the window: where it copies from, what the
//! two modes paint pixel by pixel, what marks, keeps and forgets the origin, and what shows.
use super::*;
use crate::studio::paint::RING;
use oxy_core::painting::{Brush, BrushShape, StrokeSource};

const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};
const ORIGIN: [i64; 2] = [10, 10];
const NO_ORIGIN: &str = "Carimbo · sem origem";
const TO_MARK: &str = "Ctrl+clique marca de onde copiar";
const TO_COPY: &str = "arraste para copiar · Ctrl+clique muda a origem";

fn minus(a: [i64; 2], b: [i64; 2]) -> [i64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn centre(pixel: [i64; 2]) -> [f32; 2] {
    pixel.map(|at| at as f32 + 0.5)
}

/// `on` after a stroke of `brush`, opaque and hard, through the middles of these pixels, that
/// copies what is `offset` away: every pixel the brush covers, inside `clip`, gets the one of
/// before the stroke. A source off the image, or transparent, leaves what is there.
fn cloned(
    on: &PaintImage,
    brush: &Brush,
    path: &[[i64; 2]],
    offset: [i64; 2],
    clip: Option<&PixelMask>,
) -> PaintImage {
    let mut covered = PaintImage::new(on.width, on.height, [0; 4]).unwrap();
    for part in path.windows(2) {
        let (from, to) = (centre(part[0]), centre(part[1]));
        covered.stroke_with(from, to, brush, COLOR, None).unwrap();
    }
    let mut image = on.clone();
    for y in 0..on.height {
        for x in 0..on.width {
            let [sx, sy] = [i64::from(x) + offset[0], i64::from(y) + offset[1]];
            let on_image =
                (0..i64::from(on.width)).contains(&sx) && (0..i64::from(on.height)).contains(&sy);
            if covered.pixel(x, y)[3] == 0 || clip.is_some_and(|c| !c.contains(x, y)) || !on_image {
                continue;
            }
            let source = on.pixel(sx as u32, sy as u32);
            if source[3] > 0 {
                image.set_pixel(x, y, source);
            }
        }
    }
    image
}

impl Bench {
    /// The Carimbo with a small, hard brush and no origin yet.
    fn stamp_with(change: impl FnOnce(&mut Project)) -> Self {
        let mut bench = Self::with(change);
        bench.ready_stamp();
        bench
    }
    fn ready_stamp(&mut self) {
        self.h.editor.studio.tool = PaintTool::Stamp;
        // No pixel is this far from the middle of another.
        self.h.editor.studio.options.radius = 2.4;
        self.rest(2);
    }
    /// With [`ORIGIN`] marked by a Ctrl+click, in one of the two modes.
    fn stamping(fixed: bool) -> Self {
        let mut bench = Self::stamp_with(|_| {});
        bench.kept_mut().stamp_fixed = fixed;
        bench.click_with(ORIGIN, CTRL);
        assert_eq!(bench.origin(), Some([10, 10]));
        bench.untouched("marking");
        bench
    }
    fn origin(&self) -> Option<[u32; 2]> {
        self.h.editor.stamp_origin()
    }
    fn click_with(&mut self, pixel: [i64; 2], modifiers: Modifiers) {
        let at = self.at(pixel);
        self.h.modifiers = modifiers;
        self.click_at(at);
        self.h.modifiers = Modifiers::NONE;
        self.rest(1);
    }
    fn cloned(&self, on: &PaintImage, path: &[[i64; 2]], offset: [i64; 2]) -> PaintImage {
        cloned(
            on,
            &self.h.editor.studio.options.brush(),
            path,
            offset,
            None,
        )
    }
    /// Drags between two pixels and answers with what the image has to be: the first point
    /// copies `source`.
    fn stamps(&mut self, from: [i64; 2], to: [i64; 2], source: [i64; 2], what: &str) {
        let before = self.image().clone();
        let expected = self.cloned(&before, &[from, to], minus(source, from));
        assert!(expected != before, "{what}");
        let steps = self.h.steps().0;
        self.drag(from, to);
        assert_image!(self.image(), &expected, "{what}");
        assert_eq!(self.h.steps(), (steps + 1, false), "{what}");
        assert_eq!(self.h.undo_label(), Some("Editar projeto"), "{what}");
    }
    /// The marker of the origin: the middles of the rings drawn.
    fn markers(&self) -> Vec<Pos2> {
        fn find(shape: &egui::Shape, found: &mut Vec<Pos2>) {
            match shape {
                egui::Shape::Circle(ring) if ring.stroke == RING && middle_radius(ring) == 10. => {
                    found.push(ring.center);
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
    /// The points of the dashes around where the stroke reads, and what they are clipped to.
    fn reading(&self) -> Vec<(Vec<Pos2>, Rect)> {
        fn find(shape: &egui::Shape, clip: Rect, found: &mut Vec<(Vec<Pos2>, Rect)>) {
            match shape {
                egui::Shape::Path(path)
                    if !path.closed && path.stroke == egui::epaint::PathStroke::from(RING) =>
                {
                    found.push((path.points.clone(), clip));
                }
                // egui makes a path of two points a segment.
                egui::Shape::Vec(shapes) => {
                    shapes.iter().for_each(|shape| find(shape, clip, found));
                }
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &self.h.shapes {
            find(&clipped.shape, clipped.clip_rect, &mut found);
        }
        found
    }
    /// The middle of those dashes.
    fn reads_at(&self) -> Option<Pos2> {
        let points = self.reading().into_iter().flat_map(|(points, _)| points);
        let around = points.fold(Rect::NOTHING, |around, at| around.union(Rect::from_pos(at)));
        around.is_finite().then(|| around.center())
    }
}

#[test]
fn fixo_starts_every_stroke_at_the_mark() {
    let mut bench = Bench::stamping(true);
    bench.stamps([30, 20], [42, 26], ORIGIN, "first");
    bench.stamps([50, 8], [56, 30], ORIGIN, "second");
    bench.stamps([20, 40], [8, 36], ORIGIN, "third");
}

#[test]
fn alinhado_keeps_the_distance_of_the_first_stroke() {
    let mut bench = Bench::stamping(false);
    bench.stamps([30, 20], [42, 26], ORIGIN, "first");
    // Twenty to the right and ten down of what it copies, from now on.
    bench.stamps([50, 14], [56, 30], [30, 4], "second");
    bench.stamps([28, 40], [40, 36], [8, 30], "third");
    // Marked again, at the same pixel even, it starts over.
    bench.click_with(ORIGIN, CTRL);
    bench.stamps([50, 14], [56, 30], ORIGIN, "marked again");
    bench.stamps([46, 10], [40, 12], [6, 6], "and goes on");
}

#[test]
fn changing_the_mode_starts_again_at_the_mark() {
    let mut bench = Bench::stamping(false);
    bench.stamps([30, 20], [42, 26], ORIGIN, "tied");
    bench.click("Fixo");
    bench.stamps([50, 14], [56, 30], ORIGIN, "Fixo");
    bench.click("Alinhado");
    bench.stamps([24, 34], [30, 40], ORIGIN, "Alinhado");
    // To Fixo and back with no stroke in between.
    bench.click("Fixo");
    bench.click("Alinhado");
    bench.stamps([40, 34], [46, 40], ORIGIN, "there and back");
}

#[test]
fn a_stroke_over_its_own_source_copies_what_was_there() {
    for fixed in [false, true] {
        let mut bench = Bench::stamping(fixed);
        // Two pixels away and along it: the brush goes over what it is still to copy.
        bench.stamps([12, 10], [40, 10], ORIGIN, "over itself");
    }
}

#[test]
fn opacity_and_softness_are_one_coat_of_the_core() {
    let mut bench = Bench::stamping(true);
    bench.h.editor.studio.options.opacity = 0.5;
    bench.h.editor.studio.options.softness = 0.7;
    bench.h.editor.studio.options.radius = 5.;
    // There and back, over the same pixels.
    let path = [[30, 20], [44, 20], [30, 20], [44, 20]];
    let points = path.map(|pixel| bench.at(pixel));
    bench.press_at(points[0]);
    for at in &points[1..] {
        bench.move_at(*at);
    }
    bench.release_at(points[3]);
    let source = StrokeSource {
        offset: [-20, -10],
        image: None,
    };
    let brush = bench.h.editor.studio.options.brush();
    let mut once = bench.start.clone();
    once.stroke_from(centre(path[0]), centre(path[1]), &brush, source, None)
        .unwrap();
    assert!(once != bench.start);
    assert_image!(bench.image(), &once);
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn what_holds_the_painting_holds_what_is_written_and_never_what_is_read() {
    // The origin is outside the area, and outside the selected faces.
    let mut bench = Bench::stamping(true);
    let path = [[30, 20], [42, 26]];
    let within = PixelBox::new([32, 18], [39, 30]);
    let clip = within.mask(SIZE).unwrap();
    let brush = bench.h.editor.studio.options.brush();
    bench.mark(within);
    bench.drag(path[0], path[1]);
    let expected = cloned(&bench.start, &brush, &path, [-20, -10], Some(&clip));
    assert!(expected != bench.start);
    assert_image!(bench.image(), &expected, "the area");
    bench.command(Key::Z);
    bench.h.editor.drop_paint_area();
    let faces = bench.faces();
    let face = faces[5..].to_vec();
    let lock = bench.mask(&face);
    assert!(!lock.contains(10, 10));
    let [left, top, ..] = lock.bounds().unwrap().map(i64::from);
    // Along the corner of the island, so part of the brush is off it.
    let path = [[left, top], [left + 6, top]];
    bench.h.editor.select_mesh_faces(face);
    bench.h.editor.studio.options.face_lock = true;
    bench.drag(path[0], path[1]);
    let offset = minus(ORIGIN, path[0]);
    let expected = cloned(&bench.start, &brush, &path, offset, Some(&lock));
    assert!(expected != cloned(&bench.start, &brush, &path, offset, None));
    assert_image!(bench.image(), &expected, "the faces");
    // Marking is free of both.
    bench.mark(within);
    bench.click_with([1, 1], CTRL);
    assert_eq!(bench.origin(), Some([1, 1]));
    assert_eq!(bench.marked(), Some(within));
}

#[test]
fn a_first_point_the_clip_refuses_still_says_the_distance() {
    for fixed in [false, true] {
        let mut bench = Bench::stamping(fixed);
        bench.mark(PixelBox::new([34, 0], [63, 47]));
        let clip = PixelBox::new([34, 0], [63, 47]).mask(SIZE).unwrap();
        let path = [[20, 20], [44, 20]];
        bench.drag(path[0], path[1]);
        let brush = bench.h.editor.studio.options.brush();
        let expected = cloned(&bench.start, &brush, &path, [-10, -10], Some(&clip));
        assert!(expected != bench.start);
        assert_image!(bench.image(), &expected, "{fixed}");
    }
    // A whole stroke outside ties too, and leaves no step.
    let mut bench = Bench::stamping(false);
    let there = PixelBox::new([34, 0], [63, 47]);
    bench.mark(there);
    bench.drag([20, 20], [20, 30]);
    bench.untouched("outside");
    bench.h.editor.drop_paint_area();
    bench.stamps([40, 20], [48, 20], [30, 10], "its distance");
    // The undo of another stroke is not its undo.
    bench.command(Key::Z);
    bench.stamps([40, 24], [48, 24], [30, 14], "still");
}

#[test]
fn a_source_past_the_image_or_transparent_leaves_what_is_there() {
    let mut bench = Bench::stamp_with(|_| {});
    let image = bench.h.editor.state.images.get_mut("um").unwrap();
    for y in 0..SIZE[1] {
        for x in 4..8 {
            image.set_pixel(x, y, [9, 9, 9, 0]);
        }
    }
    bench.h.editor.refresh_texture("um");
    bench.rest(2);
    bench.click_with([2, 2], CTRL);
    // Back past the corner of the source, then over the transparent strip.
    bench.stamps([30, 20], [22, 12], [2, 2], "past the image");
    bench.stamps([30, 30], [42, 30], [2, 12], "transparent");
    // A whole stroke with nothing to copy is nothing.
    let steps = bench.h.steps();
    let before = bench.image().clone();
    bench.drag([10, 6], [20, 6]);
    assert_image!(bench.image(), &before);
    assert_eq!(bench.h.steps(), steps);
}

#[test]
fn a_shift_click_starts_where_the_last_stroke_ended() {
    for fixed in [false, true] {
        let mut bench = Bench::stamping(fixed);
        bench.stamps([30, 20], [36, 20], ORIGIN, "a stroke");
        let before = bench.image().clone();
        bench.click_with([50, 34], Modifiers::SHIFT);
        let source = if fixed { ORIGIN } else { [16, 10] };
        let offset = minus(source, [36, 20]);
        let line = bench.cloned(&before, &[[36, 20], [50, 34]], offset);
        assert!(line != before);
        assert_image!(bench.image(), &line, "{fixed}");
        assert_eq!(bench.h.steps(), (2, false));
    }
    // The line of another tool's last point may be the first stroke.
    let mut bench = Bench::stamping(false);
    bench.h.editor.studio.tool = PaintTool::Brush;
    bench.click_with([30, 30], Modifiers::NONE);
    bench.h.editor.studio.tool = PaintTool::Stamp;
    let before = bench.image().clone();
    bench.click_with([50, 30], Modifiers::SHIFT);
    let line = bench.cloned(&before, &[[30, 30], [50, 30]], [-20, -20]);
    assert_image!(bench.image(), &line);
}

#[test]
fn the_button_that_marked_does_nothing_more() {
    let changes: [(&str, Change); 4] = [
        ("Ctrl held", |_| {}),
        ("Ctrl released", |b| b.h.modifiers = Modifiers::NONE),
        ("Shift", |b| b.h.modifiers = Modifiers::SHIFT),
        ("Ctrl+Z", |b| b.command(Key::Z)),
    ];
    for (what, change) in changes {
        for on_piece in [false, true] {
            let mut bench = Bench::stamping(true);
            bench.stamps([50, 40], [56, 40], ORIGIN, "something to undo");
            let (from, by) = if on_piece {
                (bench.on_piece(), vec2(10., 10.))
            } else {
                (bench.at([20, 20]), vec2(60., 40.))
            };
            bench.h.modifiers = CTRL;
            bench.press_at(from);
            let marked = bench.origin();
            assert_ne!(marked, Some([10, 10]), "{what}");
            change(&mut bench);
            let (image, steps) = (bench.image().clone(), bench.h.steps().0);
            for step in 1..4 {
                bench.move_at(from + by * step as f32);
            }
            bench.release_at(from + by * 3.);
            bench.h.modifiers = Modifiers::NONE;
            assert_image!(bench.image(), &image, "{what} {on_piece}");
            assert_eq!(bench.h.steps(), (steps, false), "{what} {on_piece}");
            assert_eq!(bench.origin(), marked, "{what} {on_piece}");
            // The next press paints again.
            let marked = marked.unwrap().map(i64::from);
            bench.stamps([30, 40], [36, 40], marked, what);
        }
    }
}

#[test]
fn alt_wins_over_ctrl_and_ctrl_over_shift() {
    let shift_ctrl = CTRL | Modifiers::SHIFT;
    for (modifiers, marks) in [
        (CTRL, true),
        (shift_ctrl, true),
        (Modifiers::ALT, false),
        (CTRL | Modifiers::ALT, false),
        (shift_ctrl | Modifiers::ALT, false),
    ] {
        for on_piece in [false, true] {
            let mut bench = Bench::stamping(false);
            // A stroke of before, for Shift to draw a line from.
            bench.stamps([30, 20], [36, 20], ORIGIN, "a stroke");
            let image = bench.image().clone();
            let (at, pixel) = if on_piece {
                let at = bench.on_piece();
                (at, image.uv_pixel(bench.h.editor.studio.hover_uv.unwrap()))
            } else {
                (bench.at([50, 40]), [50, 40])
            };
            bench.h.modifiers = modifiers;
            bench.click_at(at);
            bench.h.modifiers = Modifiers::NONE;
            let what = format!("{modifiers:?} {on_piece}");
            assert_image!(bench.image(), &image, "{what}");
            assert_eq!(bench.h.steps(), (1, false), "{what}");
            let color = bench.h.editor.qa_brush_color();
            if marks {
                assert_eq!(bench.origin(), Some(pixel), "{what}");
                assert_eq!(color, COLOR, "{what}");
            } else {
                assert_eq!(bench.origin(), Some([10, 10]), "{what}");
                assert_eq!(color, image.pixel(pixel[0], pixel[1]), "{what}");
            }
        }
    }
}

#[test]
fn the_keys_of_the_press_are_the_ones_that_count() {
    // Ctrl goes down in the middle of a stroke, and nothing changes.
    let mut bench = Bench::stamping(true);
    let (from, to) = ([30, 20], [42, 26]);
    let points = [from, [36, 23], to].map(|pixel| bench.at(pixel));
    bench.press_at(points[0]);
    bench.move_at(points[1]);
    bench.h.modifiers = CTRL;
    bench.move_at(points[2]);
    assert_eq!(bench.reads_at().map(|_| ()), Some(()), "still a stroke");
    bench.release_at(points[2]);
    bench.h.modifiers = Modifiers::NONE;
    let expected = bench.cloned(&bench.start, &[from, [36, 23], to], [-20, -10]);
    assert_image!(bench.image(), &expected);
    assert_eq!(bench.origin(), Some([10, 10]));
    assert_eq!(bench.h.steps(), (1, false));
    // A slow frame has the press with Ctrl and the key already up.
    let at = bench.at([50, 40]);
    bench.h.modifiers = CTRL;
    let press = bench.h.button(at, true);
    bench.h.modifiers = Modifiers::NONE;
    bench.move_at(at);
    bench.h.frame(vec![press]);
    bench.release_at(at);
    assert_eq!(bench.origin(), Some([50, 40]));
    assert_image!(bench.image(), &expected);
}

#[test]
fn a_ctrl_click_that_comes_whole_in_one_frame_marks() {
    for on_piece in [false, true] {
        let mut bench = Bench::stamping(false);
        let (at, pixel) = if on_piece {
            let at = bench.on_piece();
            let uv = bench.h.editor.studio.hover_uv.unwrap();
            (at, bench.start.uv_pixel(uv))
        } else {
            (bench.at([50, 40]), [50, 40])
        };
        bench.move_at(at);
        bench.h.modifiers = CTRL;
        let both = vec![bench.h.button(at, true), bench.h.button(at, false)];
        bench.h.modifiers = Modifiers::NONE;
        bench.h.frame(both);
        bench.rest(2);
        assert_ne!(pixel, [10, 10]);
        assert_eq!(bench.origin(), Some(pixel), "{on_piece}");
        bench.untouched("marking");
    }
}

#[test]
fn with_the_other_tools_ctrl_click_is_as_before() {
    let mut bench = Bench::stamping(false);
    bench.h.editor.studio.tool = PaintTool::Brush;
    bench.click_with([40, 30], CTRL);
    assert_eq!(bench.image().pixel(40, 30), COLOR);
    bench.h.editor.studio.tool = PaintTool::Select;
    bench.click_with([5, 5], CTRL);
    bench.click_with([60, 40], CTRL);
    assert_eq!(bench.h.editor.mesh_components().ids.len(), 2);
    assert_eq!(bench.origin(), Some([10, 10]));
}

#[test]
fn without_an_origin_nothing_at_all_happens() {
    let nothing = |bench: &mut Bench, what: &str| {
        let anchor = bench.h.editor.studio.line_anchor.clone();
        let messages = bench.h.editor.console.messages.len();
        assert!(bench.markers().is_empty(), "{what}");
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
            bench.h.modifiers = modifiers;
            let at = bench.at([40, 30]);
            bench.click_at(at);
            bench.drag([40, 30], [50, 20]);
            let at = bench.on_piece();
            bench.click_at(at);
            bench.press_at(at);
            bench.move_at(at + vec2(20., 20.));
            bench.move_at(at + vec2(40., 40.));
            assert!(bench.reading().is_empty(), "{what}");
            bench.release_at(at + vec2(40., 40.));
            bench.h.modifiers = Modifiers::NONE;
        }
        bench.untouched(what);
        assert!(!bench.h.unsaved(), "{what}");
        assert!(bench.h.editor.studio.line_anchor == anchor, "{what}");
        assert_eq!(bench.h.editor.console.messages.len(), messages, "{what}");
    };
    let mut bench = Bench::stamp_with(|_| {});
    nothing(&mut bench, "never marked");
    // The line of the brush stays where it was.
    bench.h.editor.studio.line_anchor = Some(LineAnchor {
        texture: "um".into(),
        size: SIZE,
        pixel: [5.5, 5.5],
        hit: None,
    });
    nothing(&mut bench, "a line to draw from");
    let mut shared = Bench::stamp_with(|project| {
        let other = project.scenes[0].entity_mut("Outra").unwrap();
        other.material.texture = Some("um".into());
    });
    assert!(shared.h.shows("Pintura pausada"));
    nothing(&mut shared, "a shared texture");
    assert_eq!(shared.h.editor.studio.shared_edit, None);
    shared.h.editor.studio.shared_edit = Some("um".into());
    shared.rest(1);
    nothing(&mut shared, "a shared texture let go");
    // A piece with no texture keeps none.
    let mut bare = Bench::new();
    let piece = bare.h.editor.scene_mut().entity_mut("Caixa").unwrap();
    piece.material.texture = None;
    assert!(bare.h.editor.save_from(""));
    bare.ready_stamp();
    let steps = bare.h.steps();
    let assets = bare.h.editor.state.project.assets.len();
    // Away from the buttons that offer one.
    let mut on_piece = 0;
    for modifiers in [Modifiers::NONE, CTRL, Modifiers::SHIFT] {
        for (x, y) in [640., 690., 740.].into_iter().zip([250., 300., 350.]) {
            bare.h.modifiers = modifiers;
            bare.click_at(pos2(x, y));
            on_piece += usize::from(bare.h.editor.studio.hover_uv.is_some());
            bare.h.modifiers = Modifiers::NONE;
        }
    }
    assert!(on_piece > 0);
    assert_eq!(bare.h.editor.state.project.assets.len(), assets);
    assert_eq!(bare.h.steps(), steps);
    assert!(!bare.h.unsaved());
}

#[test]
fn marking_works_while_the_shared_texture_waits_and_answers_nothing() {
    let mut bench = Bench::stamp_with(|project| {
        let other = project.scenes[0].entity_mut("Outra").unwrap();
        other.material.texture = Some("um".into());
    });
    assert!(bench.h.shows("Pintura pausada"));
    bench.click_with(ORIGIN, CTRL);
    assert_eq!(bench.origin(), Some([10, 10]));
    let at = bench.on_piece();
    let uv = bench.h.editor.studio.hover_uv.unwrap();
    bench.h.modifiers = CTRL;
    bench.click_at(at);
    bench.h.modifiers = Modifiers::NONE;
    assert_eq!(bench.origin(), Some(bench.start.uv_pixel(uv)));
    assert!(bench.h.shows("Pintura pausada"));
    bench.drag([30, 20], [40, 20]);
    bench.untouched("it still waits");
    assert_eq!(bench.h.editor.studio.shared_edit, None);
    assert!(!bench.h.unsaved());
}

#[test]
fn the_strokes_on_the_piece_copy_the_pixel_marked_on_it() {
    for fixed in [false, true] {
        let mut bench = Bench::stamping(fixed);
        let at = bench.on_piece();
        // Where the pixels of a drag are. The first point is the one where the drag begins.
        let points = [at, at + vec2(12., 12.), at + vec2(36., 36.)];
        let pixels = points.map(|at| {
            bench.move_at(at);
            let uv = bench.h.editor.studio.hover_uv.expect("on the piece");
            bench.start.uv_pixel(uv).map(i64::from)
        });
        assert_ne!(pixels[1], pixels[2]);
        let drag = |bench: &mut Bench| {
            bench.press_at(points[0]);
            bench.move_at(points[1]);
            bench.move_at(points[2]);
            let reads = bench.reads_at();
            bench.rest(1);
            let reads = bench.reads_at().or(reads);
            bench.release_at(points[2]);
            reads
        };
        let reads = drag(&mut bench).expect("where it reads, on the panel");
        let offset = minus(ORIGIN, pixels[1]);
        let source = [0, 1].map(|axis: usize| pixels[2][axis] + offset[axis]);
        assert!(reads.distance(bench.at(source)) < 1.5, "{reads} {source:?}");
        let expected = bench.cloned(&bench.start, &pixels[1..], offset);
        assert!(expected != bench.start);
        assert_image!(bench.image(), &expected, "{fixed}");
        assert_eq!(bench.h.steps(), (1, false));
        assert!(bench.reading().is_empty());
        // A click on the piece, and one on the texture, go on as the mode says.
        bench.command(Key::Y);
        let before = bench.image().clone();
        bench.click_at(points[0]);
        let click_offset = if fixed {
            minus(ORIGIN, pixels[0])
        } else {
            offset
        };
        let expected = bench.cloned(&before, &[pixels[0]; 2], click_offset);
        assert_image!(bench.image(), &expected, "{fixed}: a click");
    }
}

#[test]
fn ctrl_click_on_another_piece_or_beside_it_does_nothing() {
    // The Studio shows a piece with its children.
    let mut bench = Bench::stamp_with(|project| {
        let child = project.scenes[0].entity_mut("Outra").unwrap();
        child.parent = Some("Caixa".into());
    });
    bench.click_with(ORIGIN, CTRL);
    let canvas = bench.h.control(panel::CANVAS).unwrap();
    // The empty part of the view, and then the child, around the piece.
    let piece = bench.on_piece();
    let mut beside = pos2(canvas.right() + 30., canvas.top() + 60.);
    bench.move_at(beside);
    while bench.h.editor.studio.hover_uv.is_some() {
        beside.y += 20.;
        bench.move_at(beside);
    }
    bench.h.modifiers = CTRL;
    bench.click_at(beside);
    assert_eq!(bench.origin(), Some([10, 10]));
    let outra = bench.h.editor.scene_mut().entity_mut("Outra").unwrap();
    outra.transform.scale = [3.; 3];
    bench.rest(1);
    bench.click_at(piece);
    bench.h.modifiers = Modifiers::NONE;
    assert_eq!(bench.h.editor.selected.as_deref(), Some("Caixa"));
    assert_eq!(bench.origin(), Some([10, 10]));
    // Without Ctrl the click selects it, as with the brush.
    bench.click_at(piece);
    assert_eq!(bench.h.editor.selected.as_deref(), Some("Outra"));
}

#[test]
fn the_origin_waits_for_its_texture_and_its_size() {
    let mut bench = Bench::stamping(false);
    bench.stamps([30, 20], [42, 26], ORIGIN, "tied");
    let away: [(&str, Change, Change); 3] = [
        (
            "another piece",
            |b| b.h.editor.select(Some("Outra".into())),
            |b| b.h.editor.select(Some("Caixa".into())),
        ),
        (
            "another scene",
            |b| {
                let scene = b.h.editor.state.project.scenes[1].id.clone();
                b.h.show_scene(scene);
            },
            |b| {
                let scene = b.h.editor.state.project.scenes[0].id.clone();
                b.h.show_scene(scene);
                b.h.editor.select(Some("Caixa".into()));
                b.h.editor.studio.tab = StudioTab::Paint;
                b.ready_stamp();
            },
        ),
        (
            "another tab",
            |b| b.h.editor.set_tab(Tab::Scene),
            |b| b.h.editor.set_tab(Tab::Studio),
        ),
    ];
    for (index, (what, go, back)) in away.into_iter().enumerate() {
        go(&mut bench);
        bench.rest(2);
        assert!(bench.markers().is_empty(), "{what}");
        if what == "another piece" {
            assert_eq!(bench.origin(), None);
            assert!(bench.h.shows(NO_ORIGIN), "{:?}", bench.h.texts);
            bench.drag([30, 20], [40, 20]);
            let dois = bench.h.editor.state.images.get("dois").unwrap();
            assert_image!(dois, &bench.start, "{what}");
        }
        back(&mut bench);
        bench.rest(2);
        assert_eq!(bench.origin(), Some([10, 10]), "{what}");
        assert_eq!(bench.markers().len(), 1, "{what}");
        let y = 30 + 4 * index as i64;
        bench.stamps([50, y], [56, y], [30, y - 10], what);
    }
}

#[test]
fn another_image_or_moved_pixels_forget_the_origin() {
    fn agent_resizes(b: &mut Bench, size: [u32; 2]) {
        b.agent_apply(
            json!([{"op": "texture", "entity": "Caixa", "edit": {"type": "resize", "size": size}}]),
        );
    }
    let changes: [(&str, Change); 7] = [
        ("Tamanho da textura, and its undo", |b| {
            resize(b);
            assert_eq!(b.origin(), None);
            b.command(Key::Z);
        }),
        ("an agent's size, and back", |b| {
            agent_resizes(b, [32, 24]);
            agent_resizes(b, SIZE);
        }),
        ("a UV edit that carries the painting", |b| {
            let faces = b.faces();
            b.h.editor.studio.tab = StudioTab::Uv;
            b.h.editor.select_mesh_faces(faces[..1].to_vec());
            b.rest(2);
            b.h.editor.uv_nudge([1, 1]);
            assert!(b.image() != &b.start);
            b.h.editor.studio.tab = StudioTab::Paint;
        }),
        ("an agent's UV edit that carries the painting", |b| {
            b.agent_apply(
                json!([{"op": "uv_edit", "entity": "Caixa", "select": {"mode": "face", "where": {"normal": [0, 1, 0]}},
                "edit": {"type": "quarter", "turns": 1}}]),
            );
            assert!(b.image() != &b.start);
        }),
        ("Religar", |b| {
            let file = b.root.join("Imagens/nova.png");
            pattern().save(&file).unwrap();
            b.h.relink("um", "Imagens/nova.png");
        }),
        ("another project", |b| {
            let path = b.root.join(persistence::PROJECT_FILE);
            b.h.editor.lock = None;
            b.h.editor.open(path);
            b.h.editor.select(Some("Caixa".into()));
            b.h.editor.set_tab(Tab::Studio);
            b.h.editor.studio.tab = StudioTab::Paint;
        }),
        ("an independent copy", |b| b.h.editor.copy_texture("um")),
    ];
    for (what, change) in changes {
        let mut bench = Bench::stamping(false);
        change(&mut bench);
        bench.ready_stamp();
        assert_eq!(bench.origin(), None, "{what}");
        assert!(bench.markers().is_empty(), "{what}");
        assert!(bench.h.shows(NO_ORIGIN), "{what}: {:?}", bench.h.texts);
    }
}

#[test]
fn the_origin_stays_through_what_only_changes_colours() {
    let changes: [(&str, Change); 6] = [
        ("the other tools", |b| {
            for tool in [PaintTool::Brush, PaintTool::Shapes, PaintTool::Eraser] {
                b.h.editor.studio.tool = tool;
                b.drag([6, 6], [16, 16]);
            }
            b.ready_stamp();
        }),
        ("undo and redo", |b| {
            b.drag([30, 20], [40, 20]);
            b.command(Key::Z);
            assert_eq!(b.origin(), Some([10, 10]));
            b.command(Key::Y);
        }),
        ("an agent's painting and its undo", |b| {
            b.agent_apply(json!([{"op": "paint", "entity": "Caixa", "steps": [
                {"type": "rect", "from": [0, 0], "to": [63, 47], "color": "#C81E3C"}
            ]}]));
            assert_eq!(b.origin(), Some([10, 10]));
            b.h.agent("undo", json!({})).unwrap();
        }),
        ("a file for another texture", |b| {
            let file = b.root.join("Imagens/nova.png");
            pattern().save(&file).unwrap();
            b.h.relink("dois", "Imagens/nova.png");
        }),
        ("an agent's size of another texture", |b| {
            b.agent_apply(json!([{"op": "texture", "entity": "Outra", "edit": {"type": "resize", "size": [32, 24]}}]));
        }),
        ("saving", |b| b.command(Key::S)),
    ];
    for (what, change) in changes {
        let mut bench = Bench::stamping(false);
        change(&mut bench);
        bench.rest(2);
        assert_eq!(bench.origin(), Some([10, 10]), "{what}");
        assert_eq!(bench.markers().len(), 1, "{what}");
    }
}

#[test]
fn undoing_the_stroke_that_tied_starts_again_at_the_mark() {
    let mut bench = Bench::stamping(false);
    bench.stamps([30, 20], [42, 26], ORIGIN, "first");
    bench.stamps([50, 14], [56, 30], [30, 4], "second");
    bench.command(Key::Z);
    bench.stamps([46, 34], [52, 34], [26, 24], "a later stroke undone");
    bench.command(Key::Z);
    bench.command(Key::Z);
    bench.untouched_pixels();
    bench.stamps([50, 14], [56, 30], ORIGIN, "the first undone");
    // Undone and redone, the next one starts at the mark as well.
    bench.command(Key::Z);
    bench.command(Key::Y);
    bench.stamps([24, 34], [30, 34], ORIGIN, "redone");
    // An undo of what another tool painted after it keeps the distance.
    bench.h.editor.studio.tool = PaintTool::Brush;
    bench.click_with([5, 40], Modifiers::NONE);
    bench.h.editor.studio.tool = PaintTool::Stamp;
    bench.command(Key::Z);
    bench.stamps([44, 40], [50, 40], [30, 16], "another tool");
}

#[test]
fn undo_and_save_in_the_middle_of_the_first_stroke() {
    // Ctrl+Z with the button down takes the stroke back, and its tie.
    let mut bench = Bench::stamping(false);
    bench.hold([30, 20], [42, 26]);
    assert!(bench.image() != &bench.start);
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
    let at = bench.at([42, 26]);
    bench.release_at(at);
    bench.untouched_pixels();
    bench.stamps([50, 14], [56, 30], ORIGIN, "after Ctrl+Z");
    // Ctrl+S closes a step halfway, and the stroke goes on. The undo of its first part is the
    // one that lets go.
    let mut bench = Bench::stamping(false);
    let path = [[30, 20], [36, 23], [42, 26], [48, 30]];
    bench.hold(path[0], path[2]);
    bench.command(Key::S);
    assert_eq!(bench.h.editor.studio.tool, PaintTool::Stamp);
    let at = bench.at(path[3]);
    bench.move_at(at);
    bench.release_at(at);
    let whole = bench.cloned(&bench.start, &path, [-20, -10]);
    assert_image!(bench.image(), &whole);
    assert_eq!(bench.h.steps(), (2, false));
    bench.command(Key::Z);
    bench.stamps([50, 14], [56, 20], [30, 4], "half of it undone");
    bench.command(Key::Z);
    bench.command(Key::Z);
    bench.untouched_pixels();
    bench.stamps([50, 14], [56, 20], ORIGIN, "all of it undone");
}

#[test]
fn undo_in_the_middle_of_a_gesture_on_the_piece_leaves_nothing_after_it() {
    for tool in [
        PaintTool::Stamp,
        PaintTool::Brush,
        PaintTool::Eraser,
        PaintTool::Fill,
    ] {
        for key in [Key::Z, Key::Y] {
            let mut bench = Bench::stamping(false);
            bench.h.editor.studio.tool = tool;
            let at = bench.on_piece();
            bench.press_at(at);
            bench.move_at(at + vec2(12., 12.));
            bench.move_at(at + vec2(24., 24.));
            let what = format!("{tool:?} {key:?}");
            let held = bench.image().clone();
            assert!(held != bench.start, "{what}");
            bench.command(key);
            for by in [30., 36.] {
                bench.move_at(at + Vec2::splat(by));
            }
            bench.release_at(at + Vec2::splat(36.));
            if key == Key::Y {
                // Nothing to redo: the stroke stops there, as on the texture.
                assert_image!(bench.image(), &held, "{what}");
                assert_eq!(bench.h.steps(), (1, false), "{what}");
                bench.command(Key::Z);
            }
            bench.untouched_pixels();
            // Still there to redo, and the next press paints.
            bench.command(Key::Y);
            assert_image!(bench.image(), &held, "{what}");
            bench.command(Key::Z);
            bench.h.editor.studio.tool = PaintTool::Stamp;
            bench.stamps([50, 14], [56, 30], ORIGIN, &what);
        }
    }
}

impl Bench {
    fn untouched_pixels(&self) {
        assert_image!(self.image(), &self.start);
        assert_eq!(self.h.steps(), (0, false));
    }
}

#[test]
fn an_image_of_the_interface_is_stamped_as_it_is_painted() {
    let mut bench = Bench::with(|project| {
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
    bench.ready_stamp();
    bench.click_with(ORIGIN, CTRL);
    bench.stamps([30, 20], [42, 26], ORIGIN, "first");
    bench.stamps([50, 14], [56, 30], [30, 4], "second");
}

#[test]
fn s_chooses_the_carimbo_only_where_d_and_u_choose_theirs() {
    let places: [(&str, bool, Change); 6] = [
        ("the texture", true, |_| {}),
        ("the Hierarchy", true, |b| b.click("Objeto: Caixa")),
        ("a text field", false, |b| {
            b.h.editor.begin_rename();
            b.rest(3);
            assert!(b.h.editor.was_typing);
        }),
        ("a dialog", false, |b| {
            b.h.key(Key::F1, Modifiers::NONE);
            b.rest(3);
        }),
        ("Modelagem", false, |b| {
            b.h.editor.studio.tab = StudioTab::Model;
            b.rest(2);
        }),
        ("flying", false, |b| {
            let at = b.on_piece();
            b.h.frame(vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }]);
        }),
    ];
    for (what, chooses, go) in places {
        for (key, tool) in [
            (Key::S, PaintTool::Stamp),
            (Key::D, PaintTool::Gradient),
            (Key::U, PaintTool::Shapes),
        ] {
            let mut bench = Bench::tool(PaintTool::Brush);
            go(&mut bench);
            bench.h.key(key, Modifiers::NONE);
            let chosen = bench.h.editor.studio.tool;
            let expected = if chooses { tool } else { PaintTool::Brush };
            assert_eq!(chosen, expected, "{what} {key:?}");
        }
    }
    // Ctrl+S saves.
    let mut bench = Bench::tool(PaintTool::Brush);
    bench.drag([30, 20], [40, 20]);
    assert!(bench.h.unsaved());
    bench.command(Key::S);
    assert!(!bench.h.unsaved());
    assert_eq!(bench.h.editor.studio.tool, PaintTool::Brush);
}

#[test]
fn s_lands_a_floating_piece() {
    let mut bench = Bench::tool(PaintTool::Area);
    bench.mark(area());
    bench.h.key(Key::ArrowRight, Modifiers::NONE);
    assert!(bench.h.editor.studio.floating.is_some());
    assert_image!(bench.image(), &bench.start);
    bench.h.key(Key::S, Modifiers::NONE);
    bench.rest(1);
    assert!(bench.h.editor.studio.floating.is_none());
    assert_eq!(bench.h.editor.studio.tool, PaintTool::Stamp);
    assert!(bench.image() != &bench.start);
    assert_eq!(bench.h.steps(), (1, false));
}

/// The radius at the middle of the line of a circle: egui draws the line outside its radius.
fn middle_radius(ring: &egui::epaint::CircleShape) -> f32 {
    ring.radius + ring.stroke.width / 2.
}

#[test]
fn the_marker_is_on_its_pixel_at_every_zoom_and_only_with_the_carimbo() {
    let mut bench = Bench::stamping(false);
    let canvas = bench.h.control(panel::CANVAS).unwrap();
    for _ in 0..4 {
        let markers = bench.markers();
        let [marker] = markers[..] else {
            panic!("{markers:?}");
        };
        assert!(marker.distance(bench.at(ORIGIN)) < 0.1, "{marker}");
        // Over the origin itself, so it stays on the panel.
        let at = bench.at(ORIGIN);
        bench.h.editor.studio.view.zoom_about(canvas, SIZE, at, 1.8);
        bench.rest(1);
    }
    let clipped = |bench: &Bench| {
        let mut shapes = bench.h.shapes.iter();
        let ring = shapes.find(|clipped| {
            matches!(&clipped.shape, egui::Shape::Circle(ring) if middle_radius(ring) == 10. && ring.stroke == RING)
        });
        ring.expect("the marker").clip_rect
    };
    assert!(canvas.expand(0.1).contains_rect(clipped(&bench)));
    bench.h.editor.studio.view.fit();
    for tool in [PaintTool::Brush, PaintTool::Area, PaintTool::Sample] {
        bench.h.editor.studio.tool = tool;
        bench.rest(1);
        assert!(bench.markers().is_empty(), "{tool:?}");
    }
    bench.h.editor.studio.tool = PaintTool::Stamp;
    bench.h.editor.studio.tab = StudioTab::Uv;
    bench.rest(2);
    assert!(bench.markers().is_empty(), "UV");
    bench.h.editor.studio.tab = StudioTab::Paint;
    bench.rest(2);
    assert_eq!(bench.markers().len(), 1);
}

#[test]
fn the_dashes_go_around_where_the_stroke_reads_only_during_it() {
    for fixed in [false, true] {
        for shape in [BrushShape::Round, BrushShape::Square] {
            for zoom in [1., 1.6] {
                let mut bench = Bench::stamping(fixed);
                let canvas = bench.h.control(panel::CANVAS).unwrap();
                let middle = bench.at([24, 18]);
                let studio = &mut bench.h.editor.studio;
                studio.view.zoom_about(canvas, SIZE, middle, zoom);
                studio.options.shape = shape;
                studio.options.radius = 4.;
                bench.rest(1);
                let what = format!("{fixed} {shape:?} {zoom}");
                assert!(bench.reading().is_empty(), "{what}");
                for (from, to, reads) in [
                    ([24, 16], [32, 22], [18, 16]),
                    ([30, 24], [34, 28], if fixed { [14, 14] } else { [20, 22] }),
                ] {
                    bench.hold(from, to);
                    bench.rest(1);
                    let dashes = bench.reading();
                    let radius = 4. * bench.rect().width() / SIZE[0] as f32;
                    let center = bench.at(reads);
                    assert!(dashes.len() >= 8, "{what}: {}", dashes.len());
                    for (points, clip) in &dashes {
                        assert!(canvas.expand(0.1).contains_rect(*clip), "{what}");
                        for point in points {
                            let by = (*point - center).abs();
                            let away = match shape {
                                BrushShape::Round => by.length(),
                                BrushShape::Square => by.max_elem(),
                            };
                            assert!((away - radius).abs() < 0.2, "{what}: {away} {radius}");
                        }
                    }
                    // The dark line under the dashes is centred with them.
                    if shape == BrushShape::Round {
                        let under = bench.h.shapes.iter().any(|clipped| {
                            matches!(&clipped.shape, egui::Shape::Circle(ring)
                                if ring.stroke == RING_SHADOW
                                    && ring.center.distance(center) < 0.2
                                    && (middle_radius(ring) - radius).abs() < 0.2)
                        });
                        assert!(under, "{what}");
                    }
                    // The mark does not move.
                    let marker = bench.markers()[0];
                    assert!(marker.distance(bench.at(ORIGIN)) < 0.1, "{what}");
                    let at = bench.at(to);
                    bench.release_at(at);
                    assert!(bench.reading().is_empty(), "{what}: released");
                }
            }
        }
    }
}

#[test]
fn the_status_line_tells_of_the_origin() {
    let mut bench = Bench::stamp_with(|_| {});
    bench.h.editor.studio.options.radius = 4.;
    let shows = |bench: &mut Bench, title: &str, hint: &str, what: &str| {
        bench.rest(1);
        let shown = bench.h.shows(title) && bench.h.shows(hint);
        assert!(shown, "{what}: {title}: {:?}", bench.h.texts);
    };
    for (origin, title, hint) in [
        (false, NO_ORIGIN, TO_MARK),
        (true, "Carimbo · raio 4 px", TO_COPY),
    ] {
        if origin {
            bench.click_with(ORIGIN, CTRL);
        }
        for place in ["the texture", "the piece"] {
            if place == "the piece" {
                bench.on_piece();
            }
            shows(&mut bench, title, hint, place);
            bench.h.editor.studio.options.opacity = 0.6;
            shows(&mut bench, &format!("{title} · 60%"), hint, place);
            bench.h.editor.studio.options.opacity = 1.;
            bench.mark(area());
            // With the area the title leaves no room for the hint.
            let in_area = format!("{title} · na área");
            assert!(bench.h.shows(&in_area), "{place}: {:?}", bench.h.texts);
            bench.h.editor.drop_paint_area();
            let faces = bench.faces();
            bench.h.editor.select_mesh_faces(faces[..1].to_vec());
            bench.h.editor.studio.options.face_lock = true;
            let locked = format!("{title} · nas faces selecionadas");
            bench.rest(1);
            assert!(bench.h.shows(&locked), "{place}: {:?}", bench.h.texts);
            bench.h.editor.studio.options.face_lock = false;
            bench.h.editor.select_mesh_faces(Vec::new());
            let canvas = bench.h.control(panel::CANVAS).unwrap();
            bench.move_at(canvas.center());
        }
    }
}

const OPTIONS: [&str; 5] = [
    "Suavidade",
    "Redondo",
    "Alinhado",
    "Fixo",
    "Só nas faces selecionadas",
];

const MODE_TIPS: [(&str, &str); 2] = [
    ("Alinhado", "A origem anda junto com o traço."),
    ("Fixo", "Cada traço começa de novo no ponto marcado."),
];

impl Bench {
    /// The pointer resting on the control `name` shows its hover text.
    fn tells(&mut self, name: &str, tip: &str) {
        let at = self.h.control(name).expect(name).center();
        self.move_at(at);
        for _ in 0..3 {
            self.h.frame_after(1., Vec::new());
        }
        assert!(self.h.shows(tip), "{name}: {:?}", self.h.texts);
    }
}

#[test]
fn a_window_of_1440_shows_every_option_of_the_carimbo_without_the_colour() {
    let mut bench = Bench::stamp_with(|_| {});
    for text in OPTIONS.into_iter().chain(["Raio", "Opacidade"]) {
        assert!(bench.h.shows(text), "{text}: {:?}", bench.h.texts);
    }
    assert!(!bench.h.shows("Opções"), "{:?}", bench.h.texts);
    assert!(!bench.says("#C81E3C"), "the name of the colour");
    // The row ends before the Textura menu.
    let lock = bench.h.control("Só nas faces selecionadas").unwrap();
    let menu = bench.h.control("Textura").unwrap();
    assert!(lock.max.x < menu.min.x, "{lock:?} {menu:?}");
    for (name, tip) in MODE_TIPS {
        bench.tells(name, tip);
    }
    // The room is the same, but there the name stays hidden too.
    bench.h.window = vec2(1900., 900.);
    bench.rest(5);
    assert!(!bench.says("#C81E3C"), "a wider window");
    bench.h.editor.studio.tool = PaintTool::Brush;
    bench.rest(2);
    assert!(bench.says("#C81E3C"), "the brush");
}

#[test]
fn the_mode_is_chosen_on_the_row_and_in_the_menu_of_a_narrow_window() {
    let mut bench = Bench::stamp_with(|_| {});
    assert!(!bench.kept().stamp_fixed);
    bench.click("Fixo");
    assert!(bench.kept().stamp_fixed);
    let kept = *bench.kept();
    // A window opened with 920 points: Raio and Opacidade, and the rest in the menu.
    let mut bench = Bench::sized(vec2(920., 700.), |_| {});
    bench.ready_stamp();
    *bench.kept_mut() = kept;
    bench.rest(1);
    for text in ["Raio", "Opacidade"] {
        assert!(bench.h.shows(text), "{text}: {:?}", bench.h.texts);
    }
    for text in OPTIONS {
        assert!(!bench.h.shows(text), "{text}");
    }
    bench.click("Opções");
    for text in OPTIONS {
        assert!(bench.h.shows(text), "{text}: {:?}", bench.h.texts);
    }
    for (name, tip) in MODE_TIPS {
        bench.tells(name, tip);
    }
    bench.click("Alinhado");
    assert!(!bench.kept().stamp_fixed);
    bench.untouched("the options");
    assert!(!bench.h.unsaved());
}
