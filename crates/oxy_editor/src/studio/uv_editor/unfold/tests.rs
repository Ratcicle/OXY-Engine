//! What Desdobrar tells, case by case, and Desdobrar in the whole editor, frame by frame, with
//! no window.
use super::*;
use crate::{
    app::{Tab, headless::Headless},
    studio::{
        StudioTab, UvMode,
        uv_editor::toolbar::{ANGLE, ANGLE_MENU, TOOLS},
    },
};
use egui::{Event, Key, Modifiers, Rect, vec2};
use oxy_core::{
    document::{Asset, AssetKind, Entity, Layout, Primitive, Project, SceneKind, new_id},
    geometry::{Corner, MeshData, primitives, uv::UvSelection},
    persistence,
    texture_cache::TextureCache,
};
use std::path::PathBuf;

// What it tells.

/// 159 islands that became 35 at the same size, with Mover a pintura junto unticked.
const OPENED: Outcome = Outcome {
    angle: 36,
    faces: 200,
    islands: [159, 35],
    same_islands: false,
    size: [Some(1746.), Some(1727.)],
    shrunk: false,
    painted: false,
    stretched: 0,
    other_size: true,
};

#[track_caller]
fn note(outcome: Outcome, text: &str) {
    assert_eq!(outcome.told(), Told::Note(text.into()));
}
#[track_caller]
fn warning(outcome: Outcome, text: &str) {
    assert_eq!(outcome.told(), Told::Warning(text.into()));
}

#[test]
fn the_note_tells_the_islands_and_the_size() {
    note(OPENED, "Desdobrar: 159 ilhas viraram 35, no mesmo tamanho.");
    let sized = |islands: [usize; 2], after: f32| Outcome {
        islands,
        size: [Some(100.), Some(after)],
        ..OPENED
    };
    // Up to 2% the size is the same; the percent told is a whole one.
    for same in [98., 97.6, 100., 102., 102.4] {
        note(
            sized([159, 35], same),
            "Desdobrar: 159 ilhas viraram 35, no mesmo tamanho.",
        );
    }
    note(
        sized([159, 71], 89.6),
        "Desdobrar: 159 ilhas viraram 71, 10% menores.",
    );
    note(
        sized([159, 71], 97.),
        "Desdobrar: 159 ilhas viraram 71, 3% menores.",
    );
    note(
        sized([80, 20], 106.),
        "Desdobrar: 80 ilhas viraram 20, 6% maiores.",
    );
    // 50% larger warns of nothing.
    note(
        sized([80, 20], 150.),
        "Desdobrar: 80 ilhas viraram 20, 50% maiores.",
    );
    // One island, before or after.
    note(
        sized([1, 6], 100.),
        "Desdobrar: 1 ilha virou 6, no mesmo tamanho.",
    );
    note(
        sized([6, 1], 90.),
        "Desdobrar: 6 ilhas viraram 1, 10% menor.",
    );
    note(
        sized([6, 1], 110.),
        "Desdobrar: 6 ilhas viraram 1, 10% maior.",
    );
    note(
        sized([1, 2], 110.),
        "Desdobrar: 1 ilha virou 2, 10% maiores.",
    );
    // As many islands, of other faces.
    note(
        sized([10, 10], 100.),
        "Desdobrar: continuam 10 ilhas, no mesmo tamanho.",
    );
    note(sized([1, 1], 90.), "Desdobrar: continua 1 ilha, 10% menor.");
    // Faces that had no size have only the count.
    let unsized_before = Outcome {
        size: [None, Some(40.)],
        ..OPENED
    };
    note(unsized_before, "Desdobrar: 159 ilhas viraram 35.");
}

#[test]
fn islands_15_percent_smaller_are_a_warning() {
    let smaller = |islands: [usize; 2], after: f32| Outcome {
        islands,
        size: [Some(100.), Some(after)],
        ..OPENED
    };
    warning(
        smaller([159, 12], 59.),
        "Desdobrar: 159 ilhas viraram 12, mas 41% menores: menos pixels para pintar. Um ângulo \
         menor ou uma textura maior devolve o tamanho.",
    );
    warning(
        smaller([2, 1], 85.),
        "Desdobrar: 2 ilhas viraram 1, mas 15% menor: menos pixels para pintar. Um ângulo menor \
         ou uma textura maior devolve o tamanho.",
    );
    note(
        smaller([159, 12], 86.),
        "Desdobrar: 159 ilhas viraram 12, 14% menores.",
    );
    // Before the note of nothing joined.
    let alone = Outcome {
        same_islands: true,
        ..smaller([10, 10], 70.)
    };
    warning(
        alone,
        "Desdobrar: continuam 10 ilhas, mas 30% menores: menos pixels para pintar. Um ângulo \
         menor ou uma textura maior devolve o tamanho.",
    );
}

#[test]
fn what_did_not_fit_at_the_size_of_today_is_a_warning_whatever_the_percent() {
    let shrunk = |islands: [usize; 2], after: f32| Outcome {
        islands,
        size: [Some(100.), Some(after)],
        shrunk: true,
        painted: true,
        // Whatever was stretched besides, this is the reason.
        stretched: 4,
        ..OPENED
    };
    warning(
        shrunk([176, 15], 67.),
        "Desdobrar: 176 ilhas viraram 15, mas 33% menores, porque no tamanho de hoje não cabiam; \
         a pintura foi esticada junto. Ctrl+Z desfaz.",
    );
    // At least 1%.
    warning(
        shrunk([3, 1], 99.8),
        "Desdobrar: 3 ilhas viraram 1, mas 1% menor, porque no tamanho de hoje não cabia; a \
         pintura foi esticada junto. Ctrl+Z desfaz.",
    );
    // With no painting nothing was stretched with the faces.
    let plain = Outcome {
        painted: false,
        stretched: 0,
        ..shrunk([6, 6], 73.)
    };
    warning(
        plain,
        "Desdobrar: continuam 6 ilhas, mas 27% menores, porque no tamanho de hoje não cabiam. \
         Ctrl+Z desfaz.",
    );
    let alone = Outcome {
        same_islands: true,
        ..shrunk([1, 1], 80.)
    };
    warning(
        alone,
        "Desdobrar: continua 1 ilha, mas 20% menor, porque no tamanho de hoje não cabia; a \
         pintura foi esticada junto. Ctrl+Z desfaz.",
    );
}

#[test]
fn painted_faces_that_were_at_another_size_are_a_warning() {
    let stretched = |islands: [usize; 2], stretched: usize| Outcome {
        islands,
        size: [Some(2776.), Some(2776.)],
        stretched,
        ..OPENED
    };
    warning(
        stretched([32, 10], 6),
        "Desdobrar: 32 ilhas viraram 10, no mesmo tamanho, mas 6 faces que estavam noutro \
         tamanho tiveram a pintura esticada: confira na textura.",
    );
    warning(
        stretched([2, 1], 1),
        "Desdobrar: 2 ilhas viraram 1, no mesmo tamanho, mas 1 face que estava noutro tamanho \
         teve a pintura esticada: confira na textura.",
    );
    let alone = Outcome {
        same_islands: true,
        ..stretched([10, 10], 2)
    };
    warning(
        alone,
        "Desdobrar: continuam 10 ilhas, no mesmo tamanho, mas 2 faces que estavam noutro tamanho \
         tiveram a pintura esticada: confira na textura.",
    );
}

#[test]
fn painting_stretched_at_the_same_size_does_not_tell_of_another() {
    let stretched = |stretched: usize| Outcome {
        islands: [4, 6],
        size: [Some(104.), Some(104.)],
        painted: true,
        stretched,
        other_size: false,
        ..OPENED
    };
    warning(
        stretched(6),
        "Desdobrar: 4 ilhas viraram 6, no mesmo tamanho, mas 6 faces tiveram a pintura esticada: \
         confira na textura.",
    );
    warning(
        stretched(1),
        "Desdobrar: 4 ilhas viraram 6, no mesmo tamanho, mas 1 face teve a pintura esticada: \
         confira na textura.",
    );
}

#[test]
fn nothing_joined_tells_why() {
    let alone = Outcome {
        faces: 10,
        islands: [10, 10],
        same_islands: true,
        size: [Some(83.), Some(83.)],
        ..OPENED
    };
    note(
        alone,
        "Desdobrar: nenhuma face se juntou; as vizinhas dobram mais que 36°.",
    );
    // The size, when it changed less than 15%, is for the Console.
    let smaller = Outcome {
        angle: 20,
        size: [Some(83.), Some(75.)],
        ..alone
    };
    note(
        smaller,
        "Desdobrar: nenhuma face se juntou; as vizinhas dobram mais que 20°.",
    );
    let one = Outcome {
        faces: 1,
        islands: [1, 1],
        ..alone
    };
    note(
        one,
        "Desdobrar: nenhuma face se juntou; só uma está selecionada.",
    );
}

#[test]
fn the_console_has_the_numbers() {
    assert_eq!(
        OPENED.numbers("Armação"),
        "Desdobrar em Armação: 159 ilhas viraram 35, a 1727 pixels por unidade da peça (antes, \
         1746)."
    );
    let alone = Outcome {
        islands: [10, 10],
        same_islands: true,
        size: [Some(82.95), Some(82.95)],
        ..OPENED
    };
    assert_eq!(
        alone.numbers("Cilindro"),
        "Desdobrar em Cilindro: nenhuma face se juntou; as vizinhas dobram mais que 36°. 10 \
         ilhas, a 83 pixels por unidade da peça."
    );
    let smaller = Outcome {
        faces: 1,
        islands: [1, 1],
        size: [Some(83.), Some(60.4)],
        ..alone
    };
    assert_eq!(
        smaller.numbers("Cilindro"),
        "Desdobrar em Cilindro: nenhuma face se juntou; só uma está selecionada. 1 ilha, a 60 \
         pixels por unidade da peça (antes, 83)."
    );
    let kept = Outcome {
        islands: [10, 10],
        size: [Some(83.), Some(83.)],
        ..OPENED
    };
    assert_eq!(
        kept.numbers("Caneca"),
        "Desdobrar em Caneca: continuam 10 ilhas, a 83 pixels por unidade da peça (antes, 83)."
    );
    let unsized_before = Outcome {
        size: [None, Some(1.2)],
        ..OPENED
    };
    assert_eq!(
        unsized_before.numbers("Placa"),
        "Desdobrar em Placa: 159 ilhas viraram 35, a 1 pixel por unidade da peça."
    );
    let tiny = Outcome {
        size: [Some(0.31), Some(0.25)],
        ..OPENED
    };
    assert!(
        tiny.numbers("Placa")
            .contains("a 0,25 pixels por unidade da peça (antes, 0,31).")
    );
    let flat = Outcome {
        size: [None, None],
        ..OPENED
    };
    assert_eq!(
        flat.numbers("Linha"),
        "Desdobrar em Linha: 159 ilhas viraram 35."
    );
}

// The whole editor.

/// A piece made of quads, each a list of places in `points`, with the UVs at zero.
fn quads(points: &[[f32; 3]], faces: &[[usize; 4]]) -> EditableMesh {
    let mut data = MeshData::default();
    let ids: Vec<ComponentId> = points
        .iter()
        .map(|at| data.add_vertex((*at).into()).unwrap())
        .collect();
    for face in faces {
        let corners = face.iter().map(|at| Corner {
            vertex: ids[*at],
            uv: [0., 0.],
            normal: None,
        });
        data.add_face(corners.collect()).unwrap();
    }
    data.complete_edges().unwrap();
    EditableMesh::new(data).unwrap()
}

/// A screen of `turns.len() + 1` standing squares, one unit wide and tall, each turned from the
/// one before by so many degrees.
fn screen(turns: &[f32]) -> EditableMesh {
    let (mut at, mut angle) = (glam::Vec2::ZERO, 0f32);
    let mut points = vec![[0., 0., 0.], [0., 1., 0.]];
    for turn in [&[0.], turns].concat() {
        angle += turn.to_radians();
        at += glam::Vec2::from_angle(angle);
        points.extend([[at.x, 0., at.y], [at.x, 1., at.y]]);
    }
    let faces: Vec<[usize; 4]> = (0..=turns.len())
        .map(|face| [face * 2, face * 2 + 1, face * 2 + 3, face * 2 + 2])
        .collect();
    quads(&points, &faces)
}

fn ids(mesh: &EditableMesh) -> Vec<ComponentId> {
    mesh.data().faces.iter().map(|face| face.id).collect()
}

/// `mesh` as Auto UV lays it out at `density` pixels per unit: every square of a screen alone.
fn laid(mesh: &EditableMesh, size: [u32; 2], density: f32) -> EditableMesh {
    uv::auto_layout(mesh, &ids(mesh), size, Some(density))
        .unwrap()
        .mesh
}

fn cylinder() -> EditableMesh {
    primitives::generate(Primitive::Cylinder, 8, Default::default()).unwrap()
}

/// An image with no two pixels alike near one another, so one out of place shows.
fn pattern(size: [u32; 2]) -> PaintImage {
    let mut image = PaintImage::new(size[0], size[1], [0; 4]).unwrap();
    for y in 0..size[1] {
        for x in 0..size[0] {
            image.set_pixel(x, y, [(x * 7) as u8, (y * 5) as u8, (x ^ y) as u8, 255]);
        }
    }
    image
}
fn plain(size: [u32; 2]) -> PaintImage {
    PaintImage::new(size[0], size[1], [235, 231, 218, 255]).unwrap()
}

/// What a square face shows, as `side` by `side` points from its first corner.
fn picture(mesh: &EditableMesh, image: &PaintImage, face: ComponentId, side: u32) -> Vec<[u8; 4]> {
    let scale = glam::Vec2::new(image.width as f32, image.height as f32);
    let corners: Vec<glam::Vec2> = (mesh.face(face).unwrap().corners.iter())
        .map(|corner| glam::Vec2::from(corner.uv) * scale)
        .collect();
    let step = |at: u32| (at as f32 + 0.5) / side as f32;
    (0..side * side)
        .map(|at| {
            let along = (corners[1] - corners[0]) * step(at % side);
            let across = (corners[3] - corners[0]) * step(at / side);
            let at = corners[0] + along + across;
            image.pixel(at.x as u32, at.y as u32)
        })
        .collect()
}

/// The UV tab over a saved project with one texture.
struct Bench {
    h: Headless,
    root: PathBuf,
}

impl Drop for Bench {
    fn drop(&mut self) {
        // The lock of the open project is in the folder.
        self.h.editor.lock = None;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Bench {
    /// The piece and its image, with every face selected in the mode of faces.
    fn new(mesh: EditableMesh, image: PaintImage) -> Self {
        let mut piece = Entity::new("Peça", None);
        piece.mesh = Some(mesh);
        Self::of(vec![piece], image)
    }
    /// `pieces`, all with the one texture; the first is the one selected.
    fn of(pieces: Vec<Entity>, image: PaintImage) -> Self {
        let mut project = oxy_core::editing::blank_project("UV", SceneKind::ThreeD).unwrap();
        project.layout = Layout::Tree;
        project.assets.push(Asset {
            id: "atlas".into(),
            name: "Atlas".into(),
            kind: AssetKind::Texture,
            path: "atlas.png".into(),
            model: None,
        });
        let first = pieces[0].id.clone();
        for mut piece in pieces {
            piece.material.texture = Some("atlas".into());
            project.scenes[0].entities.push(piece);
        }
        let root = std::env::temp_dir().join(format!("oxy-desdobrar-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        image.save(&root.join("atlas.png")).unwrap();
        let path = root.join(persistence::PROJECT_FILE);
        persistence::save_project(&path, &project).unwrap();
        let mut h = Headless::new(Project::new("Vazio"), TextureCache::default(), None);
        h.editor.open(path);
        assert!(h.editor.lock.is_some(), "{:?}", h.editor.console.messages);
        h.editor.select(Some(first));
        h.editor.set_tab(Tab::Studio);
        h.editor.studio.tab = StudioTab::Uv;
        h.frame(Vec::new());
        h.editor.set_uv_mode(UvMode::Face);
        h.editor.uv_select_all();
        let mut bench = Self { h, root };
        bench.rest(3);
        bench
    }
    fn rest(&mut self, frames: usize) {
        for _ in 0..frames {
            self.h.frame(Vec::new());
        }
    }
    fn mesh(&mut self) -> EditableMesh {
        self.h.editor.model_source().unwrap()
    }
    fn image(&self) -> PaintImage {
        self.h.editor.state.images.get("atlas").unwrap().clone()
    }
    fn select(&mut self, faces: &[ComponentId]) {
        self.h.editor.uv_set_faces(faces.to_vec());
        self.rest(2);
    }
    fn carry(&mut self, on: bool) {
        self.h.editor.studio.uv.checks.carry = on;
        self.rest(1);
    }
    fn control(&self, name: &str) -> Rect {
        let found = self.h.control(name);
        found.unwrap_or_else(|| panic!("no {name}: {:?}", self.h.texts))
    }
    fn click(&mut self, name: &str) {
        let at = self.control(name).center();
        self.h.frame(vec![Event::PointerMoved(at)]);
        self.h.frame(vec![self.h.button(at, true)]);
        self.h.frame(vec![self.h.button(at, false)]);
        self.rest(2);
    }
    fn type_text(&mut self, text: &str) {
        self.h.frame(vec![Event::Text(text.into())]);
        self.rest(1);
    }
    fn angle(&self) -> u8 {
        self.h.editor.unfold_angle()
    }
    /// The pointer moves over a control and rests there until its tip shows: some time after a
    /// click, since a click hides the tips until the pointer moves again.
    fn hover(&mut self, label: &str) {
        let at = self.control(label).center() + vec2(1., 0.);
        self.h.frame_after(0.5, Vec::new());
        self.h.frame(vec![Event::PointerMoved(at)]);
        for _ in 0..4 {
            self.h.frame_after(0.5, Vec::new());
        }
    }
    fn menu_open(&self) -> bool {
        self.h.shows("· bolas e vasos") || self.suggestions().is_some()
    }
    /// A line of the suggestions, which is drawn as one text.
    fn suggestions(&self) -> Option<&String> {
        let mut texts = self.h.texts.iter();
        texts.find(|text| text.contains("padrão, para quase tudo"))
    }
    fn says(&self, text: &str) -> bool {
        self.h.texts.iter().any(|drawn| drawn == text)
    }
    /// The notice is in Avisos.
    fn kept(&self, text: &str) -> bool {
        self.h.notices().any(|kept| kept == text)
    }
    /// The last lines of the Console.
    fn console(&self, lines: usize) -> Vec<String> {
        let mut last: Vec<String> = (self.h.editor.console.messages.iter().rev())
            .take(lines)
            .cloned()
            .collect();
        last.reverse();
        last
    }
    fn undo(&mut self) {
        self.h.key(Key::Z, Modifiers::COMMAND | Modifiers::CTRL);
        self.rest(1);
    }
    fn redo(&mut self) {
        self.h.key(Key::Y, Modifiers::COMMAND | Modifiers::CTRL);
        self.rest(1);
    }
}

/// Three squares turned 30° and 60° from one another, each alone on the image.
fn folded_screen() -> EditableMesh {
    laid(&screen(&[30., 60.]), [128, 96], 24.)
}

/// Dobra até and its number are on one line, in the menu of the arrow.
#[test]
fn the_angle_of_the_menu_is_level_with_its_name() {
    let mut bench = Bench::new(folded_screen(), pattern([128, 96]));
    bench.click(ANGLE_MENU);
    let middle = |wanted: &str| {
        let mut shapes = bench.h.shapes.iter();
        let found = shapes.find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == wanted => {
                Some(text.pos.y + text.galley.rect.center().y)
            }
            _ => None,
        });
        found.unwrap_or_else(|| panic!("no {wanted}: {:?}", bench.h.texts))
    };
    let field = bench.control("Dobra até").center().y;
    assert!((middle("Dobra até") - field).abs() < 1.);
    assert!((middle("36°") - field).abs() < 1.);
}

#[test]
fn a_click_opens_the_faces_with_their_painting_pixel_by_pixel_in_one_step() {
    let mesh = folded_screen();
    let faces = ids(&mesh);
    let image = pattern([128, 96]);
    let mut bench = Bench::new(mesh.clone(), image.clone());
    bench.click("Desdobrar");
    // The first two are together, at the size they had; the third bends more.
    let after = bench.mesh();
    let today = uv::texel_density(&mesh, &faces, [128, 96]).unwrap();
    let core = uv::unfold_layout_within(&mesh, &faces, [128, 96], today, 36., &[]).unwrap();
    assert_eq!(after.data(), core.layout.mesh.data());
    assert_eq!(uv::islands(&after).len(), 2);
    let painted = bench.image();
    assert!(painted != image);
    for face in faces {
        assert!(
            picture(&after, &painted, face, 24) == picture(&mesh, &image, face, 24),
            "the painting of a face changed"
        );
    }
    assert!(bench.says("Desdobrar: 3 ilhas viraram 2, no mesmo tamanho."));
    assert_eq!(
        bench.console(1),
        ["Desdobrar em Peça: 3 ilhas viraram 2, a 24 pixels por unidade da peça (antes, 24)."]
    );
    assert_eq!(bench.h.editor.unread_notices(), 0);
    assert_eq!(bench.h.steps(), (1, false));
    assert_eq!(bench.h.undo_label(), Some("Desdobrar UV"));
    // One undo and one redo, back to the exact UVs and pixels.
    bench.undo();
    assert_eq!(bench.mesh().data(), mesh.data());
    assert!(bench.image() == image);
    assert_eq!(bench.h.steps(), (0, false));
    bench.redo();
    assert_eq!(bench.mesh().data(), after.data());
    assert!(bench.image() == painted);
    assert_eq!(bench.h.steps(), (1, false));
}

#[test]
fn a_repeated_click_changes_nothing_and_makes_no_step() {
    for carry in [true, false] {
        // The second one shrinks to fit the first time.
        for (mesh, size) in [
            (folded_screen(), [128, 96]),
            (laid(&cylinder(), [256, 256], 80.), [256, 256]),
            (cylinder(), [97, 61]),
        ] {
            let mut bench = Bench::new(mesh, pattern(size));
            bench.carry(carry);
            bench.click("Desdobrar");
            let (after, painted, steps) = (bench.mesh(), bench.image(), bench.h.steps());
            for _ in 0..3 {
                bench.click("Desdobrar");
                assert_eq!(bench.mesh().data(), after.data());
                assert!(bench.image() == painted);
                assert_eq!(bench.h.steps(), steps);
                assert!(
                    bench.says(
                        "Desdobrar: nenhuma face se juntou; as vizinhas dobram mais que 36°."
                    ),
                    "{:?}",
                    bench.console(3)
                );
            }
            assert!(bench.console(1)[0].starts_with("Desdobrar em Peça: nenhuma face se juntou;"));
            assert!(!bench.console(1)[0].contains("antes"));
        }
    }
}

#[test]
fn nothing_to_join_leaves_a_ready_made_shape_as_it_is() {
    // A box of a plain texture, laid out as Desdobrar lays it: no step, nor another mesh.
    let cube = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
    let mut bench = Bench::new(laid(&cube, [256, 256], 64.), plain([256, 256]));
    bench.click("Desdobrar");
    assert_eq!(bench.h.steps(), (0, false));
    assert!(!bench.h.unsaved());
    assert!(bench.says("Desdobrar: nenhuma face se juntou; as vizinhas dobram mais que 36°."));
    assert_eq!(
        bench.console(1),
        [
            "Desdobrar em Peça: nenhuma face se juntou; as vizinhas dobram mais que 36°. 6 ilhas, \
          a 64 pixels por unidade da peça."
        ]
    );
    // One face has no neighbour to bend.
    let first = ids(&cube)[0];
    bench.select(&[first]);
    bench.click("Desdobrar");
    assert!(bench.says("Desdobrar: nenhuma face se juntou; só uma está selecionada."));
}

#[test]
fn without_the_paint_the_size_is_auto_uvs_and_the_pixels_stay() {
    let mesh = folded_screen();
    let image = pattern([128, 96]);
    let mut bench = Bench::new(mesh.clone(), image.clone());
    bench.carry(false);
    bench.click("Desdobrar");
    let core = uv::unfold_layout(&mesh, &ids(&mesh), [128, 96], None, 36., &[]).unwrap();
    let after = bench.mesh();
    assert_eq!(after.data(), core.layout.mesh.data());
    assert!(bench.image() == image);
    let larger = ((core.layout.density / 24. - 1.) * 100.).round();
    assert!(larger > 2.);
    let told = format!("Desdobrar: 3 ilhas viraram 2, {larger}% maiores.");
    assert!(bench.says(&told), "{:?}", bench.h.texts);
    bench.undo();
    assert_eq!(bench.mesh().data(), mesh.data());
}

#[test]
fn some_of_the_faces_go_and_the_others_stay() {
    let size = [128, 96];
    // The last square is half the size of the others.
    let mesh = folded_screen();
    let faces = ids(&mesh);
    let last = UvSelection::from_faces(&mesh, &faces[2..]);
    let mesh = uv::scale(&mesh, &last, glam::Vec2::splat(0.5), None, size).unwrap();
    for carry in [true, false] {
        let mut bench = Bench::new(mesh.clone(), pattern(size));
        bench.carry(carry);
        bench.select(&faces[..2]);
        bench.click("Desdobrar");
        let after = bench.mesh();
        assert_eq!(after.face(faces[2]), mesh.face(faces[2]));
        let density = uv::texel_density(&after, &faces[..2], size).unwrap();
        if carry {
            // At their own size, not at that of the face left out.
            assert!((density - 24.).abs() < 1e-3, "{density}");
            assert!(bench.says("Desdobrar: 2 ilhas viraram 1, no mesmo tamanho."));
        } else {
            assert!((density - 12.).abs() < 1e-3, "{density}");
            assert_eq!(
                bench.console(2),
                [
                    "Desdobrar: 2 ilhas viraram 1, mas 50% menor: menos pixels para pintar. Um \
                     ângulo menor ou uma textura maior devolve o tamanho.",
                    "Desdobrar em Peça: 2 ilhas viraram 1, a 12 pixels por unidade da peça \
                     (antes, 24)."
                ]
            );
            assert_eq!(bench.h.editor.unread_notices(), 1);
        }
    }
}

#[test]
fn on_a_full_texture_the_faces_shrink_and_the_editor_says_why() {
    // Two squares of 32 pixels that fill their image: side by side, 64 pixels do not fit in it.
    let size = [32, 66];
    let image = pattern(size);
    let mesh = laid(&screen(&[90.]), size, 32.);
    let faces = ids(&mesh);
    let mut bench = Bench::new(mesh.clone(), image.clone());
    bench.h.editor.set_unfold_angle(100);
    bench.click("Desdobrar");
    let after = bench.mesh();
    let density = uv::texel_density(&after, &faces, size).unwrap();
    // The largest that fits across: two squares in 32 pixels.
    assert!((density - 16.).abs() < 0.02, "{density}");
    let warning = "Desdobrar: 2 ilhas viraram 1, mas 50% menor, porque no tamanho de hoje não \
                   cabia; a pintura foi esticada junto. Ctrl+Z desfaz.";
    assert_eq!(
        bench.console(2),
        [
            warning,
            "Desdobrar em Peça: 2 ilhas viraram 1, a 16 pixels por unidade da peça (antes, 32)."
        ]
    );
    assert!(bench.says(warning) && bench.says("Dispensar"));
    assert_eq!(bench.h.editor.unread_notices(), 1);
    bench.undo();
    assert_eq!(bench.mesh().data(), mesh.data());
    assert!(bench.image() == image);
    // The warning asked for that undo: it goes with it, and stays in Avisos, read.
    assert!(!bench.says(warning) && bench.kept(warning));
    assert_eq!(bench.h.editor.unread_notices(), 0);
    // Made again without an undo, what the last one told is not left over the new note.
    bench.redo();
    bench.undo();
    bench.click("Desdobrar");
    assert!(bench.says(warning));
    bench.h.editor.set_unfold_angle(20);
    bench.click("Desdobrar");
    assert!(
        bench.says("Desdobrar: 1 ilha virou 2, no mesmo tamanho."),
        "{:?}",
        bench.h.texts
    );
    assert!(!bench.says(warning));
}

#[test]
fn the_undo_of_another_step_leaves_the_warning() {
    let size = [32, 66];
    let mesh = laid(&screen(&[90.]), size, 32.);
    let mut bench = Bench::new(mesh, pattern(size));
    bench.h.editor.set_unfold_angle(100);
    bench.click("Desdobrar");
    let warning = "porque no tamanho de hoje não cabia";
    let shown = |bench: &Bench| bench.h.texts.iter().any(|text| text.contains(warning));
    assert!(shown(&bench));
    bench.h.key(Key::H, Modifiers::NONE);
    assert_eq!(bench.h.undo_label(), Some("Espelhar UV"));
    bench.undo();
    assert_eq!(bench.h.undo_label(), Some("Desdobrar UV"));
    assert!(shown(&bench));
    bench.undo();
    assert!(!shown(&bench));
}

#[test]
fn what_it_was_refused_with_leaves_the_screen_on_the_next_one() {
    // Forty squares that join nothing, with no place on the image yet: all do not fit, one does.
    let mesh = screen(&[8.; 39]);
    let mut bench = Bench::new(mesh.clone(), pattern([8, 8]));
    bench.h.editor.set_unfold_angle(0);
    bench.click("Desdobrar");
    let refused = bench.console(1).remove(0);
    assert!(
        refused.starts_with("Não há espaço livre na textura para essas faces"),
        "{refused}"
    );
    // Fewer faces, as it asks for: the note is not hidden under the refusal.
    bench.select(&ids(&mesh)[..1]);
    assert!(bench.says(&refused));
    bench.click("Desdobrar");
    assert!(!bench.says(&refused) && bench.kept(&refused));
    assert!(
        bench.says("Desdobrar: nenhuma face se juntou; só uma está selecionada."),
        "{:?}",
        bench.h.texts
    );
}

#[test]
fn faces_smaller_than_the_rest_are_told_as_auto_uv_tells_them() {
    // The atlas of a cube fills its image, as that of "Cheia" in the native flow.
    let cube = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
    let face = ids(&cube)[0];
    for carry in [false, true] {
        let mut bench = Bench::new(cube.clone(), plain([256, 256]));
        bench.carry(carry);
        bench.select(&[face]);
        bench.click("Desdobrar");
        assert_eq!(bench.h.steps(), (1, false));
        let last = bench.console(1);
        assert_eq!(last[0] == SMALLER, !carry, "{last:?}");
    }
}

#[test]
fn what_fits_at_no_size_is_refused_and_nothing_changes() {
    let mesh = primitives::generate(Primitive::Sphere, 16, Default::default()).unwrap();
    for carry in [true, false] {
        let mut bench = Bench::new(mesh.clone(), pattern([8, 8]));
        bench.carry(carry);
        bench.h.editor.set_unfold_angle(0);
        bench.click("Desdobrar");
        let last = bench.console(1);
        assert!(
            last[0].starts_with("Não há espaço livre na textura para essas faces: nem reduzidas"),
            "{last:?}"
        );
        assert_eq!(bench.mesh().data(), mesh.data());
        assert_eq!(bench.h.steps(), (0, false));
        assert!(
            !bench
                .h
                .texts
                .iter()
                .any(|text| text.starts_with("Desdobrar:"))
        );
    }
}

#[test]
fn a_shared_texture_waits_for_the_choice_only_while_the_paint_goes_along() {
    let piece = |name: &str| {
        let mut piece = Entity::new(name, None);
        piece.mesh = Some(folded_screen());
        piece
    };
    let pieces = || vec![piece("Uma"), piece("Outra")];
    let image = pattern([128, 96]);
    let mut bench = Bench::of(pieces(), image.clone());
    bench.click("Desdobrar");
    bench.click(ANGLE_MENU);
    assert!(!bench.menu_open());
    assert_eq!(bench.h.steps(), (0, false));
    bench.h.editor.studio.shared_edit = Some("atlas".into());
    bench.rest(2);
    bench.click("Desdobrar");
    assert_eq!(bench.h.steps(), (1, false));
    assert!(bench.image() != image);
    // Without the paint the pixels of the other piece are not touched, and there is no wait.
    let mut bench = Bench::of(pieces(), image.clone());
    bench.carry(false);
    bench.click("Desdobrar");
    assert_eq!(bench.h.steps(), (1, false));
    assert!(bench.image() == image);
}

#[test]
fn the_button_and_its_arrow_are_off_together_with_the_tip_of_auto_uv() {
    let mesh = folded_screen();
    let mut bench = Bench::new(mesh.clone(), pattern([128, 96]));
    for (mode, why) in [
        (
            UvMode::Point,
            "Use o modo Ilha ou Face para escolher as faces.",
        ),
        (UvMode::Face, "Selecione uma face."),
        (UvMode::Island, "Selecione uma ilha."),
    ] {
        bench.h.editor.set_uv_mode(mode);
        if mode != UvMode::Point {
            bench.select(&[]);
        }
        bench.rest(2);
        assert_eq!(bench.h.editor.uv_refusal(Tool::Unfold), Some(why));
        assert_eq!(bench.h.editor.uv_refusal(Tool::Auto), Some(why));
        for half in ["Desdobrar", ANGLE_MENU] {
            bench.click(half);
            assert!(!bench.menu_open(), "{mode:?} {half}");
            bench.hover(half);
            assert!(bench.says(why), "{mode:?} {half}: {:?}", bench.h.texts);
        }
        assert_eq!(bench.mesh().data(), mesh.data());
    }
    assert_eq!(bench.h.steps(), (0, false));
}

#[test]
fn the_arrow_opens_the_menu_under_the_whole_button_and_a_suggestion_only_sets_the_angle() {
    let mesh = laid(&cylinder(), [256, 256], 60.);
    let mut bench = Bench::new(mesh.clone(), pattern([256, 256]));
    bench.click(ANGLE_MENU);
    assert!(bench.menu_open());
    let (name, arrow) = (bench.control("Desdobrar"), bench.control(ANGLE_MENU));
    assert_eq!(name.right(), arrow.left());
    // The field starts 5 points in from the left of the menu and 24 tall; its label is before
    // it, under the name and not under the arrow.
    let first = bench.control("20°");
    assert!(
        (first.left() - (name.left() + 5.)).abs() <= 1.,
        "{first:?} {name:?}"
    );
    assert!((first.width() - 210.).abs() <= 1., "{first:?}");
    let field = bench.control(ANGLE);
    assert!(
        (field.size() - vec2(48., 24.)).abs().max_elem() <= 1.,
        "{field:?}"
    );
    assert!(bench.says("DESDOBRAR") && bench.says("36°"));
    let note = "Com Mover a pintura junto, as ilhas ficam no tamanho de hoje.";
    assert!(bench.says(note));
    // A suggestion changes the value and closes the menu, without unfolding.
    bench.click("45°");
    assert!(!bench.menu_open());
    assert_eq!((bench.angle(), bench.h.steps()), (45, (0, false)));
    assert_eq!(bench.mesh().data(), mesh.data());
    // The note goes with the box, and the tip of the name has the angle.
    bench.carry(false);
    bench.click(ANGLE_MENU);
    assert!(bench.menu_open() && bench.says("45°") && !bench.says(note));
    // The arrow closes what it opened.
    bench.click(ANGLE_MENU);
    assert!(!bench.menu_open());
    bench.carry(true);
    bench.hover("Desdobrar");
    assert!(bench.says(&Tool::Unfold.tip(45)), "{:?}", bench.h.texts);
    // At 45° the eight walls join.
    bench.click("Desdobrar");
    assert!(bench.says("Desdobrar: 10 ilhas viraram 3, no mesmo tamanho."));
}

#[test]
fn a_typed_angle_counts_when_the_name_is_clicked() {
    let mesh = folded_screen();
    let mut bench = Bench::new(mesh, pattern([128, 96]));
    let mut typed = |text: &str| {
        bench.click(ANGLE_MENU);
        bench.click(ANGLE);
        assert!(bench.menu_open(), "a click on the field keeps the menu");
        bench.h.key(Key::A, Modifiers::COMMAND | Modifiers::CTRL);
        if text.is_empty() {
            bench.type_text("7");
            bench.h.key(Key::Backspace, Modifiers::NONE);
        } else {
            bench.type_text(text);
        }
        assert!(bench.menu_open(), "typing keeps the menu");
        bench.click("Desdobrar");
        assert!(!bench.menu_open());
        let islands = uv::islands(&bench.mesh()).len();
        let angle = bench.angle();
        bench.undo();
        bench.undo();
        (angle, islands)
    };
    assert_eq!(typed("60"), (60, 1));
    assert_eq!(typed("12°"), (12, 3));
    assert_eq!(typed("29,6"), (30, 2));
    // Out of range it takes the nearest; with nothing left in the field, the one it had.
    assert_eq!(typed("999"), (180, 1));
    assert_eq!(typed("29"), (29, 3));
    assert_eq!(typed(""), (29, 3));
    assert_eq!(typed("abc"), (29, 3));
    // Enter confirms, Esc leaves without it, and neither unfolds.
    for (key, kept) in [(Key::Enter, 50), (Key::Escape, 50)] {
        bench.click(ANGLE_MENU);
        bench.click(ANGLE);
        bench.type_text(if key == Key::Enter { "50" } else { "77" });
        bench.h.key(key, Modifiers::NONE);
        bench.rest(2);
        assert_eq!(bench.menu_open(), key == Key::Enter);
        if key == Key::Enter {
            bench.click(ANGLE_MENU);
        }
        assert_eq!((bench.angle(), bench.h.steps().0), (kept, 0), "{key:?}");
    }
}

#[test]
fn the_keys_typed_in_the_field_are_not_those_of_the_tab() {
    let mesh = folded_screen();
    let mut bench = Bench::new(mesh.clone(), pattern([128, 96]));
    let first = ids(&mesh)[0];
    bench.select(&[first]);
    for narrow in [false, true] {
        if narrow {
            bench.h.window = vec2(920., 600.);
            bench.rest(3);
        }
        bench.click(if narrow { "Opções" } else { ANGLE_MENU });
        bench.click(ANGLE);
        for (key, modifiers) in [
            (Key::R, Modifiers::NONE),
            (Key::H, Modifiers::NONE),
            (Key::V, Modifiers::NONE),
            (Key::Num1, Modifiers::NONE),
            (Key::Num3, Modifiers::NONE),
            (Key::ArrowLeft, Modifiers::NONE),
            (Key::ArrowRight, Modifiers::NONE),
            (Key::ArrowUp, Modifiers::NONE),
            (Key::ArrowDown, Modifiers::NONE),
            (Key::Delete, Modifiers::NONE),
            (Key::Backspace, Modifiers::NONE),
            (Key::A, Modifiers::COMMAND | Modifiers::CTRL),
            (Key::Escape, Modifiers::NONE),
        ] {
            bench.h.key(key, modifiers);
            assert_eq!(bench.mesh().data(), mesh.data(), "{key:?} {narrow}");
            let uv = bench.h.editor.qa_uv().unwrap();
            assert_eq!((uv.mode, uv.faces), (UvMode::Face, vec![first]), "{key:?}");
        }
        assert_eq!(bench.h.steps(), (0, false));
        assert!(!bench.h.keyboard_on_control());
        assert!(bench.h.control(ANGLE).is_none(), "Esc closed the menu");
    }
    // Out of the field they are the tab's again.
    bench.h.key(Key::H, Modifiers::NONE);
    assert_eq!(bench.h.undo_label(), Some("Espelhar UV"));
}

#[test]
fn the_menu_of_the_arrow_is_ready_for_a_number() {
    let mesh = folded_screen();
    let mut bench = Bench::new(mesh.clone(), pattern([128, 96]));
    // Typed right after the arrow, digit by digit, with their keys.
    let mut typed = |digits: [(Key, &str); 2]| {
        bench.click(ANGLE_MENU);
        assert!(bench.h.keyboard_on_control() && bench.menu_open());
        for (key, digit) in digits {
            let press = bench.h.key_event(key, true);
            bench.h.frame(vec![press, Event::Text(digit.into())]);
            let release = bench.h.key_event(key, false);
            bench.h.frame(vec![release]);
        }
        bench.h.key(Key::Enter, Modifiers::NONE);
        bench.rest(1);
        assert!(bench.menu_open() && !bench.h.keyboard_on_control());
        assert_eq!(bench.h.editor.qa_uv().unwrap().mode, UvMode::Face);
        bench.click(ANGLE_MENU);
        assert!(!bench.menu_open());
        bench.angle()
    };
    assert_eq!(typed([(Key::Num3, "3"), (Key::Num0, "0")]), 30);
    assert_eq!(typed([(Key::Num2, "2"), (Key::Num1, "1")]), 21);
    assert_eq!(bench.h.steps(), (0, false));
    // What an edit left with Esc had typed does not come back.
    bench.click(ANGLE_MENU);
    bench.type_text("77");
    bench.h.key(Key::Escape, Modifiers::NONE);
    bench.rest(1);
    assert!(!bench.menu_open());
    bench.click(ANGLE_MENU);
    assert!(
        bench.says("21°") && !bench.says("77"),
        "{:?}",
        bench.h.texts
    );
    bench.click("Desdobrar");
    assert_eq!(bench.angle(), 21);
}

#[test]
fn with_the_angle_on_the_screen_no_key_is_of_the_tab_nor_of_the_piece() {
    let mesh = folded_screen();
    let mut bench = Bench::new(mesh.clone(), pattern([128, 96]));
    let pieces = bench.h.editor.scene().entities.len();
    let first = ids(&mesh)[0];
    bench.select(&[first]);
    for narrow in [false, true] {
        if narrow {
            bench.h.window = vec2(920., 600.);
            bench.rest(3);
        }
        bench.click(if narrow { "Opções" } else { ANGLE_MENU });
        if !narrow {
            // Confirmed: the menu stays, and the keyboard is out of the field.
            bench.h.key(Key::Enter, Modifiers::NONE);
            bench.rest(1);
        }
        assert!(!bench.h.keyboard_on_control());
        for (key, modifiers) in [
            (Key::ArrowUp, Modifiers::NONE),
            (Key::R, Modifiers::NONE),
            (Key::H, Modifiers::NONE),
            (Key::Num3, Modifiers::NONE),
            (Key::Delete, Modifiers::NONE),
            (Key::D, Modifiers::COMMAND | Modifiers::CTRL),
            (Key::A, Modifiers::COMMAND | Modifiers::CTRL),
        ] {
            bench.h.key(key, modifiers);
            assert_eq!(bench.h.editor.scene().entities.len(), pieces, "{key:?}");
            assert_eq!(bench.mesh().data(), mesh.data(), "{key:?} {narrow}");
            let uv = bench.h.editor.qa_uv().unwrap();
            assert_eq!((uv.mode, uv.faces), (UvMode::Face, vec![first]), "{key:?}");
        }
        assert_eq!(bench.h.steps(), (0, false));
        assert!(bench.h.control(ANGLE).is_some(), "the menu is still open");
        bench.h.key(Key::Escape, Modifiers::NONE);
        bench.rest(1);
        assert!(bench.h.control(ANGLE).is_none(), "Esc closed the menu");
    }
    // With the menu closed they are the tab's again, and Ctrl+Z works with it open.
    bench.h.key(Key::H, Modifiers::NONE);
    assert_eq!(bench.h.undo_label(), Some("Espelhar UV"));
    bench.click("Opções");
    bench.undo();
    assert_eq!(bench.h.steps(), (0, false));
}

#[test]
fn a_click_on_the_piece_that_closes_a_menu_selects_nothing() {
    let mesh = primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
    let faces = ids(&mesh);
    let mut bench = Bench::new(laid(&mesh, [256, 256], 64.), plain([256, 256]));
    let selected = |bench: &mut Bench| bench.h.editor.qa_uv().unwrap().faces;
    let click = |bench: &mut Bench, at: egui::Pos2, at_once: bool| {
        bench.h.frame(vec![Event::PointerMoved(at)]);
        let (down, up) = (bench.h.button(at, true), bench.h.button(at, false));
        if at_once {
            bench.h.frame(vec![down, up]);
        } else {
            bench.h.frame(vec![down]);
            bench.h.frame(vec![up]);
        }
        // Not the first half of a double click.
        bench.h.frame_after(1., Vec::new());
    };
    // Where the piece is in the view, right of the texture.
    let canvas = bench.control("Imagem da textura");
    bench.select(&[]);
    let at = (200..700)
        .step_by(40)
        .flat_map(|y| (0..8).map(move |x| (x, y)))
        .map(|(x, y)| egui::pos2(canvas.right() + 20. + x as f32 * 40., y as f32))
        .find(|at| {
            click(&mut bench, *at, false);
            !selected(&mut bench).is_empty()
        })
        .expect("the piece is in the view");
    for at_once in [false, true] {
        bench.select(&faces);
        bench.click(ANGLE_MENU);
        bench.type_text("45");
        click(&mut bench, at, at_once);
        assert!(!bench.menu_open());
        assert_eq!(selected(&mut bench), faces, "at once: {at_once}");
        assert_eq!(bench.angle(), 45);
        // The next click is one on the piece.
        click(&mut bench, at, at_once);
        assert_eq!(selected(&mut bench).len(), 1, "at once: {at_once}");
    }
}

#[test]
fn in_a_narrow_window_the_button_and_the_field_are_a_line_of_opcoes() {
    let mesh = folded_screen();
    let mut bench = Bench::new(mesh.clone(), pattern([128, 96]));
    bench.h.window = vec2(920., 600.);
    bench.rest(3);
    assert!(bench.h.control("Desdobrar").is_none());
    bench.click("Opções");
    // After Auto UV, before Projetar da vista, with the field and without the arrow.
    let line = bench.control("Desdobrar");
    let field = bench.control(ANGLE);
    assert!(bench.control("Auto UV").bottom() <= line.top());
    assert!(line.bottom() <= bench.control("Projetar da vista").top());
    assert_eq!(line.center().y, field.center().y);
    assert!((line.width() - 63.).abs() <= 1., "{line:?}");
    // 6 points, the label and 4 points before the field: about 176 in all.
    assert!(
        (field.right() - line.left() - 176.).abs() <= 3.,
        "{line:?} {field:?}"
    );
    assert!(bench.h.control(ANGLE_MENU).is_none());
    assert!(bench.says(ANGLE) && !bench.menu_open());
    // The field does not close the menu, nor does a box.
    bench.click(ANGLE);
    bench.type_text("60");
    bench.click("Mover a pintura junto");
    assert_eq!(bench.angle(), 60);
    assert!(!bench.h.editor.studio.uv.checks.carry);
    bench.click("Mover a pintura junto");
    assert!(bench.h.control(ANGLE).is_some());
    assert_eq!(bench.mesh().data(), mesh.data());
    // What is typed and not confirmed counts for the button, which closes the menu.
    bench.click(ANGLE);
    bench.type_text("20");
    bench.click("Desdobrar");
    assert!(bench.h.control(ANGLE).is_none());
    assert_eq!((bench.angle(), bench.h.steps()), (20, (0, false)));
    assert!(bench.says("Desdobrar: nenhuma face se juntou; as vizinhas dobram mais que 20°."));
    bench.click("Opções");
    bench.click(ANGLE);
    bench.type_text("60");
    bench.click("Desdobrar");
    assert!(bench.says("Desdobrar: 3 ilhas viraram 1, no mesmo tamanho."));
    assert_eq!(bench.h.steps(), (1, false));
    // With nothing selected the line is off.
    bench.select(&[]);
    bench.click("Opções");
    bench.click(ANGLE);
    assert!(!bench.h.keyboard_on_control());
}

#[test]
fn at_1440_the_whole_row_fits_beside_the_panels_as_they_open() {
    let mut bench = Bench::new(folded_screen(), pattern([128, 96]));
    bench.rest(2);
    let mut left = 0.;
    for tool in TOOLS {
        let rect = bench.control(tool.label());
        assert!(rect.left() >= left, "{} is out of its place", tool.label());
        left = rect.right();
    }
    let arrow = bench.control(ANGLE_MENU);
    assert!(arrow.right() < bench.control("Projetar da vista").left());
    assert!(bench.h.control("Opções").is_none());
    // Mover a pintura junto is the last, with room to spare before the Textura menu.
    assert!(bench.control("Mover a pintura junto").right() + 8. <= bench.control("Textura").left());
}

#[test]
fn painted_faces_of_several_sizes_are_told_and_plain_ones_are_not() {
    let size = [128, 96];
    // Four squares, the last at half the size of the others.
    let mesh = laid(&screen(&[30., 30., 30.]), size, 24.);
    let faces = ids(&mesh);
    let last = UvSelection::from_faces(&mesh, &faces[3..]);
    let mesh = uv::scale(&mesh, &last, glam::Vec2::splat(0.5), None, size).unwrap();
    let warning = "Desdobrar: 4 ilhas viraram 1, no mesmo tamanho, mas 1 face que estava noutro \
                   tamanho teve a pintura esticada: confira na textura.";
    let fine = "Desdobrar: 4 ilhas viraram 1, no mesmo tamanho.";
    // A face of one colour looks the same at any size, whatever is painted on the others.
    let mut dotted = plain(size);
    let first = glam::Vec2::from(mesh.face(faces[0]).unwrap().corners[1].uv);
    let at = (first * glam::Vec2::new(128., 96.)).as_uvec2() + 3;
    dotted.set_pixel(at.x, at.y, [9, 9, 9, 255]);
    for (image, carry, told) in [
        (pattern(size), true, warning),
        (plain(size), true, fine),
        (dotted, true, fine),
    ] {
        let mut bench = Bench::new(mesh.clone(), image);
        bench.carry(carry);
        bench.click("Desdobrar");
        assert!(bench.says(told), "{:?}", bench.console(3));
        assert_eq!(
            bench.h.editor.unread_notices(),
            usize::from(told == warning)
        );
    }
    // Without the paint nothing is stretched with it.
    let mut bench = Bench::new(mesh, pattern(size));
    bench.carry(false);
    bench.click("Desdobrar");
    assert!(!bench.h.texts.iter().any(|text| text.contains("esticada")));
}

#[test]
fn painting_stretched_in_one_direction_is_told_too() {
    // The ready-made shapes on a texture of twice the size, as Tamanho da textura leaves them:
    // their faces are wider or taller on it than on the piece, at about one size.
    let size = [512, 512];
    for (primitive, told) in [
        (
            Primitive::Cube,
            "Desdobrar: 4 ilhas viraram 6, no mesmo tamanho, mas 6 faces tiveram a pintura \
             esticada: confira na textura.",
        ),
        (
            Primitive::Cylinder,
            "Desdobrar: 3 ilhas viraram 10, no mesmo tamanho, mas 10 faces tiveram a pintura \
             esticada: confira na textura.",
        ),
    ] {
        let mesh = primitives::generate(primitive, 8, Default::default()).unwrap();
        let mut data = mesh.data().clone();
        for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
            corner.uv = corner.uv.map(|at| at * 0.5);
        }
        let mesh = EditableMesh::new(data).unwrap();
        for painted in [true, false] {
            let image = if painted { pattern(size) } else { plain(size) };
            let mut bench = Bench::new(mesh.clone(), image);
            bench.click("Desdobrar");
            assert_eq!(bench.says(told), painted, "{:?}", bench.console(2));
            assert_eq!(bench.h.editor.unread_notices(), usize::from(painted));
            // Unfolded, they are as they are on the piece: turned and moved, nothing stretches.
            bench.h.editor.set_unfold_angle(100);
            bench.click("Desdobrar");
            assert_eq!(bench.h.steps(), (2, false));
            assert!(
                !bench.h.texts.iter().any(|text| text.contains("esticada")),
                "{:?}",
                bench.console(2)
            );
        }
    }
}

#[test]
fn folded_faces_keep_their_size_click_after_click() {
    // Two bent squares and a flat one, in a row.
    let mesh = quads(
        &[
            [0., 0., 0.],
            [0., 0., 1.],
            [1., 0.4, 0.],
            [1., 0., 1.],
            [2., 0., 0.],
            [2., 0.4, 1.],
            [3., 0., 0.],
            [3., 0.4, 1.],
        ],
        &[[0, 1, 3, 2], [2, 3, 5, 4], [4, 5, 7, 6]],
    );
    assert!(mesh.prepared().folded.len() >= 2);
    let size = [128, 128];
    let image = pattern(size);
    let mut bench = Bench::new(laid(&mesh, size, 30.), image.clone());
    for _ in 0..3 {
        bench.click("Desdobrar");
        assert_eq!(bench.h.steps(), (0, false));
        assert!(bench.image() == image);
        assert_eq!(bench.h.editor.unread_notices(), 0, "{:?}", bench.console(2));
        assert!(bench.console(1)[0].ends_with("3 ilhas, a 30 pixels por unidade da peça."));
    }
}

#[test]
fn a_fresh_cube_is_told_smaller_and_not_stretched() {
    // Its atlas fills the image: the six faces, square as they are, do not fit at that size.
    let mut bench = Bench::of(
        vec![Entity::new("Novo", Some(Primitive::Cube))],
        plain([256, 256]),
    );
    bench.click("Desdobrar");
    let last = bench.console(2);
    assert!(
        last[0].ends_with(" porque no tamanho de hoje não cabiam. Ctrl+Z desfaz."),
        "{last:?}"
    );
    assert!(bench.says(&last[0]));
    let any = |texts: &[String]| texts.iter().any(|text| text.contains("esticada"));
    assert!(!any(&bench.h.texts) && !any(&last));
}

#[test]
fn a_fresh_shape_raises_no_warning_of_painting() {
    for primitive in [Primitive::Cylinder, Primitive::Sphere, Primitive::Cone] {
        let bench = || {
            Bench::of(
                vec![Entity::new("Nova", Some(primitive))],
                plain([512, 512]),
            )
        };
        let mut bench = bench();
        bench.click("Desdobrar");
        let last = bench.console(2);
        assert!(last[1].starts_with("Desdobrar em Nova: "), "{last:?}");
        assert!(!last[0].contains("noutro tamanho"), "{last:?}");
        assert!(!last[0].contains("esticada"), "{last:?}");
        // The shape became a mesh in the same step.
        assert_eq!(bench.h.steps(), (1, false));
        bench.undo();
        let entities = &bench.h.editor.scene().entities;
        assert!(
            entities
                .iter()
                .any(|entity| entity.primitive == Some(primitive))
        );
    }
}

#[test]
fn faces_without_a_size_take_auto_uvs() {
    // Every UV at zero: nothing to keep.
    let mesh = screen(&[30., 60.]);
    let mut bench = Bench::new(mesh.clone(), pattern([128, 96]));
    bench.click("Desdobrar");
    let core = uv::unfold_layout(&mesh, &ids(&mesh), [128, 96], None, 36., &[]).unwrap();
    assert_eq!(bench.mesh().data(), core.layout.mesh.data());
    assert!(
        bench.says("Desdobrar: 1 ilha virou 2."),
        "{:?}",
        bench.h.texts
    );
    let last = bench.console(1);
    assert!(!last[0].contains("antes") && last[0].contains("pixels por unidade"));
}

#[test]
fn the_angle_is_the_editors_and_is_there_after_a_restart() {
    let mut bench = Bench::new(folded_screen(), pattern([128, 96]));
    assert_eq!(bench.angle(), 36);
    bench.click(ANGLE_MENU);
    bench.click("20°");
    // Nothing of it goes into the project.
    assert!(!bench.h.unsaved());
    let mut next = Bench::new(folded_screen(), pattern([128, 96]));
    assert_eq!(next.angle(), 36);
    next.h.editor.qa_open_after(&bench.h.editor);
    next.rest(2);
    assert_eq!(next.angle(), 20);
    next.click("Desdobrar");
    assert!(next.says("Desdobrar: nenhuma face se juntou; as vizinhas dobram mais que 20°."));
}
