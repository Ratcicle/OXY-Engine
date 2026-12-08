//! The drag of Gradiente in the whole editor.
use super::*;
use oxy_core::{geometry::ComponentId, studio::paint::faces_mask};

const SECOND: [u8; 4] = [10, 220, 130, 255];
const IDLE: &str = "arraste do começo ao fim, na textura";
const DRAGGING: &str = "solte para pintar · Esc desiste";

impl Bench {
    /// Gradiente is the tool, from one opaque colour to another.
    pub(super) fn gradient() -> Self {
        Self::gradient_with(|_| {})
    }
    pub(super) fn gradient_with(change: impl FnOnce(&mut Project)) -> Self {
        Self::with(change).with_gradient()
    }
    pub(super) fn with_gradient(mut self) -> Self {
        let bench = &mut self;
        bench.h.editor.studio.tool = PaintTool::Gradient;
        bench.h.editor.studio.second = SECOND;
        bench.rest(2);
        self
    }
    pub(super) fn kept_mut(&mut self) -> &mut KeptOptions {
        &mut self.h.editor.studio.options.kept
    }
    pub(super) fn faces(&mut self) -> Vec<ComponentId> {
        let mesh = self.h.editor.model_source().unwrap();
        mesh.data().faces.iter().map(|face| face.id).collect()
    }
    /// The pixels of the image `faces` show, as Preencher fills them.
    pub(super) fn mask(&mut self, faces: &[ComponentId]) -> PixelMask {
        let mesh = self.h.editor.model_source().unwrap();
        faces_mask(&mesh, faces, SIZE, self.h.editor.paints_nearest()).unwrap()
    }
    /// `on` with the gradient of these colours between two pixels, as the core lays it.
    pub(super) fn laid(
        &self,
        on: &PaintImage,
        ends: [[i64; 2]; 2],
        colors: [[u8; 4]; 2],
        mask: &PixelMask,
    ) -> PaintImage {
        let options = &self.h.editor.studio.options;
        let gradient = Gradient {
            from: ends[0],
            to: ends[1],
            colors,
            opacity: options.opacity,
            bands: options.kept.banded.then_some(options.kept.bands),
        };
        let mut image = on.clone();
        assert_eq!(image.gradient(&gradient, Some(mask)), Ok(true));
        image
    }
    pub(super) fn click(&mut self, name: &str) {
        let at = self.h.control(name).expect(name).center();
        self.press_at(at);
        self.release_at(at);
        // A menu fades in over a few frames.
        self.rest(20);
    }
}

/// The pixel in the middle of `mask`.
pub(super) fn middle(mask: &PixelMask) -> [i64; 2] {
    let [left, top, right, bottom] = mask.bounds().unwrap();
    [(left + right) / 2, (top + bottom) / 2].map(i64::from)
}

/// No pixel outside `mask` is another, and some inside is.
fn only_inside(now: &PaintImage, before: &PaintImage, mask: &PixelMask) {
    let mut changed = 0;
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            if now.pixel(x, y) != before.pixel(x, y) {
                assert!(mask.contains(x, y), "{x}, {y}");
                changed += 1;
            }
        }
    }
    assert!(changed > 0);
}

#[test]
fn a_gradient_paints_the_face_where_it_starts_in_one_step() {
    for (opacity, bands) in [(1., None), (0.5, None), (1., Some(4)), (1., Some(256))] {
        let mut bench = Bench::gradient();
        bench.h.editor.studio.options.opacity = opacity;
        bench.kept_mut().banded = bands.is_some();
        bench.kept_mut().bands = bands.unwrap_or(4);
        let faces = bench.faces();
        let mask = bench.mask(&faces[2..3]);
        // It ends over another face, which is not painted.
        let ends = [middle(&mask), middle(&bench.mask(&faces[4..5]))];
        let expected = bench.laid(&bench.start, ends, [COLOR, SECOND], &mask);
        only_inside(&expected, &bench.start, &mask);
        bench.hold(ends[0], ends[1]);
        assert_image!(bench.image(), &expected, "{opacity} {bands:?}");
        assert_eq!(bench.h.steps(), (0, true));
        let to = bench.at(ends[1]);
        bench.release_at(to);
        assert_image!(bench.image(), &expected);
        assert_eq!(bench.h.steps(), (1, false));
        bench.command(Key::Z);
        assert_image!(bench.image(), &bench.start);
        bench.command(Key::Y);
        assert_image!(bench.image(), &expected);
    }
}

#[test]
fn bands_are_flat_colours_from_the_first_to_the_second() {
    let mut bench = Bench::gradient();
    bench.kept_mut().banded = true;
    bench.kept_mut().bands = 3;
    let faces = bench.faces();
    let mask = bench.mask(&faces[..1]);
    let [left, _, right, _] = mask.bounds().unwrap().map(i64::from);
    let [_, row] = middle(&mask);
    bench.drag([left, row], [right, row]);
    let mut colors: Vec<_> = (left..=right)
        .map(|x| bench.image().pixel(x as u32, row as u32))
        .collect();
    colors.dedup();
    let between = [105, 125, 95, 255];
    assert_eq!(colors, [COLOR, between, SECOND]);
}

#[test]
fn the_whole_piece_and_the_selected_faces() {
    let mut bench = Bench::gradient();
    let faces = bench.faces();
    let ends = [middle(&bench.mask(&faces[..1])), [60, 44]];
    bench.kept_mut().whole_piece = true;
    let whole = bench.mask(&faces);
    bench.drag(ends[0], ends[1]);
    let expected = bench.laid(&bench.start, ends, [COLOR, SECOND], &whole);
    assert_image!(bench.image(), &expected);
    bench.command(Key::Z);

    // The lock takes every selected face, wherever the drag starts and whatever Onde says.
    bench.h.editor.select_mesh_faces(faces[3..5].to_vec());
    let selected = bench.mask(&faces[3..5]);
    bench.h.editor.studio.options.face_lock = true;
    for whole_piece in [false, true] {
        bench.kept_mut().whole_piece = whole_piece;
        bench.drag(ends[0], ends[1]);
        let expected = bench.laid(&bench.start, ends, [COLOR, SECOND], &selected);
        assert!(!selected.contains(ends[0][0] as u32, ends[0][1] as u32));
        assert_image!(bench.image(), &expected, "{whole_piece}");
        assert_eq!(bench.h.steps(), (1, false));
        bench.command(Key::Z);
    }
    // Without the lock, or with no face selected, it is Onde again.
    bench.kept_mut().whole_piece = false;
    bench.h.editor.studio.options.face_lock = false;
    let first = bench.mask(&faces[..1]);
    let expected = bench.laid(&bench.start, ends, [COLOR, SECOND], &first);
    bench.drag(ends[0], ends[1]);
    assert_image!(bench.image(), &expected, "no lock");
    bench.command(Key::Z);
    bench.h.editor.studio.options.face_lock = true;
    bench.h.editor.select_mesh_faces(Vec::new());
    bench.drag(ends[0], ends[1]);
    assert_image!(bench.image(), &expected, "no face selected");
}

/// Gives the cube `name` a mesh whose islands take the columns of the image from `left` to
/// `left` plus a half, and the texture "um".
pub(super) fn half(project: &mut Project, name: &str, left: f32, nearest: bool) {
    let piece = project.scenes[0].entity_mut(name).unwrap();
    oxy_core::geometry::primitives::convert(piece).unwrap();
    let mut data = piece.mesh.as_ref().unwrap().data().clone();
    for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
        corner.uv[0] = left + corner.uv[0] * 0.5;
    }
    piece.mesh = Some(oxy_core::geometry::EditableMesh::new(data).unwrap());
    piece.material.texture = Some("um".into());
    piece.material.nearest = nearest;
}

#[test]
fn the_islands_of_another_piece_in_the_same_texture_stay_as_they_were() {
    for nearest in [true, false] {
        for whole_piece in [false, true] {
            let mut bench = Bench::gradient_with(|project| {
                half(project, "Caixa", 0., nearest);
                half(project, "Outra", 0.5, nearest);
            });
            // The texture is shared: nothing is painted before the choice.
            bench.drag([10, 10], [60, 40]);
            assert_image!(bench.image(), &bench.start);
            assert_eq!(bench.h.steps(), (0, false));
            bench.h.editor.studio.shared_edit = Some("um".into());
            bench.kept_mut().whole_piece = whole_piece;
            bench.rest(2);
            let others = {
                let scene = bench.h.editor.scene();
                let mesh = scene.entity("Outra").unwrap().mesh.clone().unwrap();
                piece_mask(&mesh, SIZE).unwrap()
            };
            let faces = bench.faces();
            for face in &faces {
                let before = bench.image().clone();
                let from = middle(&bench.mask(&[*face]));
                bench.drag(from, [from[0] + 7, from[1] + 5]);
                assert!(bench.image() != &before, "{face}");
                for [x, y] in others.pixels() {
                    let now = bench.image().pixel(x, y);
                    assert_eq!(now, bench.start.pixel(x, y), "{x}, {y}: {nearest}");
                }
            }
            assert_eq!(bench.h.steps(), (faces.len(), false));
        }
    }
}

#[test]
fn a_drag_that_starts_beside_every_face_paints_nothing() {
    // The islands take the left half: the right one is nobody's.
    let mut bench = Bench::gradient_with(|project| half(project, "Caixa", 0., true));
    bench.hold([50, 20], [10, 20]);
    assert!(!bench.dragging());
    assert!(bench.says(IDLE));
    let messages = bench.h.editor.console.messages.len();
    bench.given_up("beside every face");
    assert_eq!(bench.h.editor.console.messages.len(), messages);
    // The whole piece does not ask where it starts.
    bench.kept_mut().whole_piece = true;
    let faces = bench.faces();
    let mask = bench.mask(&faces);
    let ends = [[50, 20], [10, 20]];
    bench.drag(ends[0], ends[1]);
    let expected = bench.laid(&bench.start, ends, [COLOR, SECOND], &mask);
    assert_image!(bench.image(), &expected);
}

#[test]
fn overlapping_islands_take_the_face_preencher_takes() {
    // Every face on the same place of the image, in halves: two sets that overlap in part.
    let mut bench = Bench::gradient_with(|project| {
        let piece = project.scenes[0].entity_mut("Caixa").unwrap();
        oxy_core::geometry::primitives::convert(piece).unwrap();
        let mut data = piece.mesh.as_ref().unwrap().data().clone();
        let square = [[0., 0.], [0.5, 0.], [0.5, 0.5], [0., 0.5]];
        for (index, face) in data.faces.iter_mut().enumerate() {
            for (corner, uv) in face.corners.iter_mut().zip(square) {
                corner.uv = uv.map(|side: f32| side + index as f32 * 0.05);
            }
        }
        piece.mesh = Some(oxy_core::geometry::EditableMesh::new(data).unwrap());
    });
    let faces = bench.faces();
    let (from, to) = ([28, 20], [34, 30]);
    let first = bench.mask(&faces[..1]);
    bench.drag(from, to);
    let expected = bench.laid(&bench.start, [from, to], [COLOR, SECOND], &first);
    assert_image!(bench.image(), &expected, "the first face");
    bench.command(Key::Z);
    // One of them selected is the one meant, without the lock too.
    bench.h.editor.select_mesh_faces(vec![faces[3]]);
    let chosen = bench.mask(&faces[3..4]);
    bench.drag(from, to);
    let expected = bench.laid(&bench.start, [from, to], [COLOR, SECOND], &chosen);
    assert_image!(bench.image(), &expected, "the selected face");
}

#[test]
fn a_transparent_end_leaves_what_is_there() {
    let clear = [255, 255, 255, 0];
    let mut bench = Bench::gradient();
    let faces = bench.faces();
    let mask = bench.mask(&faces[..1]);
    let [left, _, right, _] = mask.bounds().unwrap().map(i64::from);
    let [_, row] = middle(&mask);
    let ends = [[left, row], [right, row]];
    // Transparente, and a second colour that is transparent, are the same gradient.
    for fade in [true, false] {
        bench.kept_mut().fade = fade;
        bench.h.editor.studio.second = if fade { SECOND } else { clear };
        bench.drag(ends[0], ends[1]);
        let expected = bench.laid(&bench.start, ends, [COLOR, clear], &mask);
        assert_image!(bench.image(), &expected, "{fade}");
        let last = [right as u32, row as u32];
        let kept = bench.start.pixel(last[0], last[1]);
        assert_eq!(bench.image().pixel(last[0], last[1]), kept);
        bench.command(Key::Z);
    }
    // From a transparent first colour it comes in from nothing.
    bench.h.editor.studio.color = clear;
    bench.h.editor.studio.second = SECOND;
    bench.drag(ends[0], ends[1]);
    let expected = bench.laid(&bench.start, ends, [clear, SECOND], &mask);
    assert_image!(bench.image(), &expected);
    bench.command(Key::Z);
    // With both transparent there is nothing to paint, and no step.
    bench.kept_mut().fade = true;
    bench.drag(ends[0], ends[1]);
    assert_image!(bench.image(), &bench.start);
    assert_eq!(bench.h.steps(), (0, false));
}

#[test]
fn a_gradient_that_ends_where_it_starts_leaves_no_step_and_no_error() {
    let mut bench = Bench::gradient();
    let faces = bench.faces();
    let from = middle(&bench.mask(&faces[..1]));
    let messages = bench.h.editor.console.messages.len();
    let at = bench.at(from);
    bench.press_at(at);
    assert!(bench.dragging());
    bench.release_at(at);
    assert_image!(bench.image(), &bench.start);
    assert_eq!(bench.h.steps(), (0, false));
    assert!(!bench.h.editor.state.images.has_dirty());
    // So does one that comes back to its first pixel.
    bench.hold(from, [from[0] + 6, from[1]]);
    assert!(bench.image() != &bench.start);
    bench.move_at(at);
    assert_image!(bench.image(), &bench.start);
    bench.release_at(at);
    assert_eq!(bench.h.steps(), (0, false));
    assert!(!bench.h.editor.state.images.has_dirty());
    assert_eq!(bench.h.editor.console.messages.len(), messages);
}

#[test]
fn shift_holds_the_line_to_45_degrees_in_whole_pixels() {
    assert_eq!(snapped([5, 5], [5, 5]), [5, 5]);
    assert_eq!(snapped([5, 5], [25, 10]), [25, 5]);
    assert_eq!(snapped([5, 5], [2, 40]), [5, 40]);
    assert_eq!(snapped([5, 5], [15, 11]), [13, 13]);
    assert_eq!(snapped([5, 5], [-15, 25]), [-15, 25]);
    // Around the whole circle: a row, a column or an exact diagonal, never more than half of
    // 45° away from the pointer.
    for degrees in 0..360 {
        let angle = f64::from(degrees).to_radians();
        let to = [angle.cos(), angle.sin()].map(|side| (side * 10_000.).round() as i64);
        let end = snapped([0, 0], to);
        let [x, y] = end.map(i64::abs);
        assert!(x == 0 || y == 0 || x == y, "{degrees}: {end:?}");
        let away = (end[1] as f64).atan2(end[0] as f64) - angle;
        let away = away.sin().atan2(away.cos()).to_degrees().abs();
        assert!(away <= 22.51, "{degrees}: {away}");
    }
    // The farthest a pointer is read from a pixel of an image.
    let far = [i64::from(i32::MIN), i64::from(i32::MAX)];
    for to in [[far[0]; 2], [far[1]; 2], far] {
        let [x, y] = snapped([8191, 8191], to).map(|end| (end - 8191).abs());
        assert_eq!(x, y);
    }

    let mut bench = Bench::gradient();
    bench.kept_mut().whole_piece = true;
    let faces = bench.faces();
    let mask = bench.mask(&faces);
    bench.h.modifiers = Modifiers::SHIFT;
    bench.hold([10, 10], [40, 14]);
    let row = bench.laid(&bench.start, [[10, 10], [40, 10]], [COLOR, SECOND], &mask);
    assert_image!(bench.image(), &row);
    // Shift counts at each frame.
    bench.h.modifiers = Modifiers::NONE;
    bench.rest(1);
    let free = bench.laid(&bench.start, [[10, 10], [40, 14]], [COLOR, SECOND], &mask);
    assert_image!(bench.image(), &free);
    bench.h.modifiers = Modifiers::SHIFT;
    let to = bench.at([40, 14]);
    bench.release_at(to);
    assert_image!(bench.image(), &row);
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn the_end_may_be_past_the_image() {
    let mut bench = Bench::gradient();
    let faces = bench.faces();
    let mask = bench.mask(&faces[..1]);
    let from = middle(&mask);
    let start = bench.at(from);
    bench.press_at(start);
    let out = pos2(WINDOW.x - 60., bench.at([0, 60]).y);
    bench.move_at(out);
    let to = pixel_at(bench.rect(), SIZE, out);
    assert!(to[0] > i64::from(SIZE[0]) && to[1] > i64::from(SIZE[1]));
    let expected = bench.laid(&bench.start, [from, to], [COLOR, SECOND], &mask);
    assert_image!(bench.image(), &expected);
    bench.release_at(out);
    assert_image!(bench.image(), &expected);
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn the_pixels_it_paints_are_found_once_for_the_whole_drag() {
    let mut bench = Bench::gradient();
    let faces = bench.faces();
    let first = bench.mask(&faces[..1]);
    let from = middle(&first);
    bench.hold(from, [from[0] + 5, from[1]]);
    let mask = |bench: &Bench| {
        let drag = bench.h.editor.studio.drag.as_ref().unwrap();
        std::sync::Arc::as_ptr(drag.clip.as_ref().unwrap())
    };
    let made = mask(&bench);
    let uploads = bench.h.editor.studio.canvas_uploads;
    for by in 6..12 {
        let to = bench.at([from[0] + by, from[1] + by]);
        bench.move_at(to);
    }
    bench.rest(2);
    assert_eq!(mask(&bench), made);
    let moved = bench.h.editor.studio.canvas_uploads;
    assert!(moved > uploads);
    // A pointer that rests sends nothing.
    bench.rest(10);
    assert_eq!(bench.h.editor.studio.canvas_uploads, moved);
    // Only the box around the face is drawn in and put back.
    let [left, top, right, bottom] = first.bounds().unwrap();
    let drag = bench.h.editor.studio.drag.as_ref().unwrap();
    let face = PixelBox::new([left, top], [right, bottom]);
    assert_eq!(drag.preview.as_ref().unwrap().shown(), Some(face));
}

#[test]
fn a_gradient_ends_where_the_button_went_up() {
    let mut bench = Bench::gradient();
    bench.kept_mut().whole_piece = true;
    let faces = bench.faces();
    let mask = bench.mask(&faces);
    bench.h.modifiers = Modifiers::SHIFT;
    bench.hold([10, 10], [20, 12]);
    let (end, after) = (bench.at([40, 14]), bench.at([5, 44]));
    let release = bench.h.button(end, false);
    bench.h.modifiers = Modifiers::NONE;
    bench.h.frame(vec![release, Event::PointerMoved(after)]);
    bench.rest(2);
    let row = bench.laid(&bench.start, [[10, 10], [40, 10]], [COLOR, SECOND], &mask);
    assert_image!(bench.image(), &row);
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn every_way_of_giving_up_leaves_the_image_as_it_was() {
    let ways: [(&str, Change); 7] = [
        ("Esc", |b| b.h.key(Key::Escape, Modifiers::NONE)),
        ("Ctrl+Z", |b| b.command(Key::Z)),
        ("Ctrl+Y", |b| b.command(Key::Y)),
        ("focus", |b| {
            b.h.focused = false;
            b.rest(1);
            b.h.focused = true;
        }),
        ("Formas", |b| b.h.editor.studio.tool = PaintTool::Shapes),
        ("a refused batch", |b| {
            let unknown = Command::SetStartScene { scene: new_id() };
            assert!(b.h.editor.execute_agent(&[unknown]).is_err());
        }),
        ("Esc after a save", |b| {
            b.command(Key::S);
            b.rest(2);
            assert!(b.dragging());
            b.h.key(Key::Escape, Modifiers::NONE);
        }),
    ];
    for (what, give_up) in ways {
        let mut bench = Bench::gradient();
        bench.kept_mut().whole_piece = true;
        bench.hold([10, 10], [50, 30]);
        assert!(bench.image() != &bench.start, "{what}");
        give_up(&mut bench);
        bench.rest(1);
        bench.given_up(what);
    }
}

#[test]
fn a_save_in_the_middle_writes_no_gradient_and_the_release_is_one_step() {
    let mut bench = Bench::gradient();
    bench.kept_mut().whole_piece = true;
    bench.hold([10, 10], [50, 30]);
    let drawn = bench.image().clone();
    bench.command(Key::S);
    let file = PaintImage::load(&bench.root.join("Imagens/um.png")).unwrap();
    assert_image!(file, bench.start);
    bench.rest(1);
    assert!(bench.dragging());
    assert_image!(bench.image(), &drawn);
    let to = bench.at([50, 30]);
    bench.release_at(to);
    assert_image!(bench.image(), &drawn);
    assert_eq!(bench.h.steps(), (1, false));
    bench.command(Key::Z);
    assert_image!(bench.image(), &bench.start);
}

#[test]
fn an_image_of_the_interface_is_painted_whole() {
    let mut bench = Bench::gradient_with(|project| {
        let mut image = Entity::new("Retrato", None);
        image.id = "Retrato".into();
        image.ui = Some(oxy_core::document::UiElement {
            texture: Some("um".into()),
            ..Default::default()
        });
        project.scenes[0].entities.push(image);
    });
    bench.h.editor.select(Some("Retrato".into()));
    bench.h.editor.studio.shared_edit = Some("um".into());
    bench.rest(3);
    let ends = [[2, 3], [60, 40]];
    bench.drag(ends[0], ends[1]);
    let whole = PixelBox::image(SIZE).mask(SIZE).unwrap();
    let expected = bench.laid(&bench.start, ends, [COLOR, SECOND], &whole);
    assert_image!(bench.image(), &expected);
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn the_status_line_tells_where_the_gradient_goes() {
    let mut bench = Bench::gradient();
    let says = |bench: &Bench, title: &str, hint: &str| {
        let shown = bench.h.shows(title) && bench.h.shows(hint);
        assert!(shown, "{title}: {:?}", bench.h.texts);
    };
    says(&bench, "Gradiente · até a segunda cor", IDLE);
    let faces = bench.faces();
    let from = middle(&bench.mask(&faces[..1]));
    bench.hold(from, [from[0] + 5, from[1]]);
    bench.rest(1);
    says(&bench, "Gradiente · até a segunda cor", DRAGGING);
    bench.h.key(Key::Escape, Modifiers::NONE);
    let to = bench.at(from);
    bench.release_at(to);
    bench.kept_mut().fade = true;
    bench.kept_mut().banded = true;
    bench.rest(1);
    says(&bench, "Gradiente · até transparente · 4 faixas", IDLE);
    // The widest title still leaves room for what to do next.
    bench.kept_mut().fade = false;
    bench.kept_mut().bands = 256;
    bench.hold(from, [from[0] + 5, from[1]]);
    bench.rest(1);
    says(
        &bench,
        "Gradiente · até a segunda cor · 256 faixas",
        DRAGGING,
    );
}

#[test]
fn over_the_piece_the_line_says_where_to_draw_a_gradient() {
    let mut bench = Bench::gradient();
    let at = bench.on_piece();
    bench.rest(1);
    assert!(bench.says(ON_PIECE), "{:?}", bench.h.texts);
    bench.press_at(at);
    bench.move_at(at + vec2(15., 15.));
    bench.move_at(at + vec2(30., 30.));
    assert!(!bench.dragging());
    bench.given_up("over the piece");
}

#[test]
fn the_guide_goes_from_a_ring_to_the_last_pixel() {
    let mut bench = Bench::gradient();
    bench.kept_mut().whole_piece = true;
    bench.hold([10, 10], [30, 20]);
    bench.rest(1);
    let ends = [bench.at([10, 10]), bench.at([30, 20])];
    let guides = |bench: &Bench| {
        let (mut lines, mut rings) = (0, 0);
        for clipped in &bench.h.shapes {
            match &clipped.shape {
                egui::Shape::LineSegment { points, stroke }
                    if [RING, RING_SHADOW].contains(stroke) =>
                {
                    let near = |index: usize| (points[index] - ends[index]).length() < 0.6;
                    lines += usize::from(near(0) && near(1));
                }
                egui::Shape::Circle(ring) if [RING, RING_SHADOW].contains(&ring.stroke) => {
                    rings += usize::from(
                        (ring.center - ends[0]).length() < 0.6
                            // Centred on it: egui draws the line outside the radius.
                            && ring.radius + ring.stroke.width / 2. == START_RING,
                    );
                }
                _ => {}
            }
        }
        (lines, rings)
    };
    assert_eq!(guides(&bench), (2, 2));
    bench.release_at(ends[1]);
    assert_eq!(guides(&bench), (0, 0));
}

const OPTIONS: [&str; 3] = ["Faixas", "Opacidade", "Só nas faces selecionadas"];

#[test]
fn a_window_of_1440_shows_every_option_of_gradiente() {
    let mut bench = Bench::gradient();
    for (whole_piece, place) in [(false, "Onde: face"), (true, "Onde: peça")] {
        bench.kept_mut().whole_piece = whole_piece;
        bench.kept_mut().bands = if whole_piece { 256 } else { 4 };
        bench.rest(2);
        for text in ["Segunda cor", "Transparente", place]
            .into_iter()
            .chain(OPTIONS)
        {
            assert!(bench.h.shows(text), "{text}: {:?}", bench.h.texts);
        }
        assert!(!bench.h.shows("Opções"), "{:?}", bench.h.texts);
        assert!(bench.says("#C81E3C"), "the name of the colour");
    }
}

#[test]
fn the_options_are_chosen_on_the_row_and_in_the_menu_of_a_narrow_window() {
    let mut bench = Bench::gradient();
    bench.click("Transparente");
    bench.click("Faixas");
    bench.click("Onde: face");
    bench.click("Peça inteira");
    let kept = *bench.kept();
    assert_eq!(
        (kept.fade, kept.banded, kept.whole_piece),
        (true, true, true)
    );
    let mut bench = Bench::sized(vec2(820., 600.), |_| {}).with_gradient();
    *bench.kept_mut() = kept;
    bench.rest(1);
    for text in ["Segunda cor", "Transparente", "Opções"] {
        assert!(bench.h.shows(text), "{text}: {:?}", bench.h.texts);
    }
    for text in OPTIONS.into_iter().chain(["Onde: peça"]) {
        assert!(!bench.h.shows(text), "{text}");
    }
    bench.click("Opções");
    for text in OPTIONS.into_iter().chain(["Onde: peça"]) {
        assert!(bench.h.shows(text), "{text}: {:?}", bench.h.texts);
    }
    bench.click("Faixas");
    bench.click("Onde: peça");
    bench.click("Face");
    let kept = *bench.kept();
    assert_eq!(
        (kept.fade, kept.banded, kept.whole_piece),
        (true, false, false)
    );
    assert_image!(bench.image(), &bench.start);
    assert_eq!(bench.h.steps(), (0, false));
}

/// In the menus of a narrow window the numbers have the box they have on the row, on the line of
/// their name.
#[test]
fn the_fields_of_the_menus_have_their_box() {
    let field = |bench: &Bench, name: &str, number: &str| {
        let text = |text: &str| {
            let mut found = bench.h.shapes.iter().rev();
            found.find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(shape) if shape.galley.text() == text => {
                    Some(shape.galley.rect.translate(shape.pos.to_vec2()))
                }
                _ => None,
            })
        };
        let name = text(name).unwrap_or_else(|| panic!("no {name}"));
        let number = text(number).unwrap_or_else(|| panic!("no {number}"));
        let boxed = bench.h.shapes.iter().any(|clipped| {
            matches!(&clipped.shape, egui::Shape::Rect(shape)
                if shape.fill == egui::Color32::from_rgb(48, 48, 52)
                    && (shape.rect.height() - 24.).abs() < 0.1
                    && shape.rect.contains_rect(number))
        });
        assert!(boxed, "{name:?} {number:?}");
        let apart = (name.center().y - number.center().y).abs();
        assert!(apart < 1., "{name:?} {number:?}");
    };
    let mut bench = Bench::sized(vec2(820., 600.), |_| {}).with_gradient();
    bench.kept_mut().banded = true;
    bench.rest(1);
    bench.click("Opções");
    field(&bench, "Faixas", "4");
    field(&bench, "Opacidade", "100%");
    let mut bench = Bench::new();
    bench.h.editor.studio.tool = PaintTool::Fill;
    bench.rest(2);
    bench.click("Preencher: vizinhos");
    field(&bench, "Tolerância", "0");
}

/// A window of 1440 narrowed to 920 keeps the width of the Hierarquia and leaves the view small:
/// the status line still has a title, whatever the tool and its options.
#[test]
fn a_narrowed_window_always_has_a_title() {
    let mut bench = Bench::gradient();
    let faces = bench.faces();
    bench.h.editor.select_mesh_faces(faces[..1].to_vec());
    bench.h.window = vec2(920., 600.);
    bench.rest(4);
    let mut short = 0;
    for (tool, name) in [
        (PaintTool::Brush, "Pincel"),
        (PaintTool::Eraser, "Borracha"),
        (PaintTool::Stamp, "Carimbo · sem origem"),
        (PaintTool::Fill, "Preencher"),
        (PaintTool::Gradient, "Gradiente"),
        (PaintTool::Shapes, "Formas"),
    ] {
        for (locked, opacity, long) in [
            (false, 1., false),
            (false, 1., true),
            (false, 0.6, true),
            (true, 0.6, true),
        ] {
            let studio = &mut bench.h.editor.studio;
            studio.tool = tool;
            studio.options.face_lock = locked;
            studio.options.opacity = opacity;
            studio.options.radius = 40.;
            let kept = &mut studio.options.kept;
            (kept.banded, kept.outline) = (long, long);
            bench.rest(1);
            let title = |text: &&String| **text == name || text.starts_with(&format!("{name} · "));
            let shown = bench.h.texts.iter().find(title);
            let what = format!("{tool:?} {locked} {opacity} {long}");
            let shown = shown.unwrap_or_else(|| panic!("{what}: {:?}", bench.h.texts));
            short += usize::from(shown == name && tool != PaintTool::Stamp);
            if tool == PaintTool::Gradient && !locked {
                assert!(
                    shown.starts_with("Gradiente · até a segunda cor"),
                    "{shown}"
                );
            }
        }
    }
    assert!(short > 0);
}

#[test]
fn d_chooses_gradiente_and_the_studio_keeps_its_options() {
    let mut bench = Bench::new();
    bench.h.key(Key::D, Modifiers::NONE);
    assert_eq!(bench.h.editor.studio.tool, PaintTool::Gradient);
    let kept = KeptOptions {
        fade: true,
        banded: true,
        bands: 9,
        whole_piece: true,
        ..Default::default()
    };
    *bench.kept_mut() = kept;
    bench.rest(1);
    let scene = bench.h.editor.state.project.scenes[1].id.clone();
    bench.h.show_scene(scene);
    assert_eq!(bench.kept(), &kept);
    assert_eq!(bench.h.steps(), (0, false), "no option is in the project");
}
