//! The whole editor in small windows, and back in large ones: what the panels show keeps to
//! their width, and the panels take back the width a small window took from them.
use super::headless::Headless;
use super::*;
use egui::{Event, pos2, vec2};
use oxy_core::animation::{Clip, Interpolation, Keyframe, SAME_INSTANT};

const LONG: &str = "Movimento, física e articulações editáveis";
const LEFT: &str = "Braço Esq";
const RIGHT: &str = "Braço Dir";

/// What the last frame drew as text: the text, where, and the part of the screen it may show in.
fn texts(h: &Headless) -> Vec<(String, Rect, Rect)> {
    fn read(shape: &egui::Shape, clip: Rect, found: &mut Vec<(String, Rect, Rect)>) {
        match shape {
            egui::Shape::Text(text) => found.push((
                text.galley.text().to_owned(),
                text.galley.rect.translate(text.pos.to_vec2()),
                clip,
            )),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| read(shape, clip, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &h.shapes {
        read(&clipped.shape, clipped.clip_rect, &mut found);
    }
    found
}

/// Where `text` is, the last one drawn.
fn text_rect(h: &Headless, text: &str) -> Rect {
    let texts = texts(h);
    let found = texts.iter().rev().find(|(drawn, ..)| drawn == text);
    found
        .unwrap_or_else(|| panic!("no {text}: {:?}", h.texts))
        .1
}

fn rest(h: &mut Headless, frames: usize) {
    for _ in 0..frames {
        h.frame(Vec::new());
    }
}

fn resize(h: &mut Headless, width: f32, height: f32) {
    h.window = vec2(width, height);
    rest(h, 4);
}

fn panel_width(h: &Headless, id: &'static str) -> f32 {
    let state = egui::containers::panel::PanelState::load(&h.editor.context, id.into());
    state.expect("the panel").rect.width()
}

/// A model with an arm at each side and an animation with both at rest, in a scene of a long
/// name, open in the Cena tab.
fn model() -> Headless {
    let mut project = oxy_core::editing::blank_project("Janela", SceneKind::ThreeD).unwrap();
    let scene = &mut project.scenes[0];
    scene.name = LONG.into();
    let owner = Entity::new("Boneco", None);
    let mut clip = Clip::new("Acenar");
    let mut arms = Vec::new();
    for (name, side) in [(LEFT, -0.8), (RIGHT, 0.8)] {
        let mut arm = Entity::new(name, Some(Primitive::Cube));
        arm.id = name.into();
        arm.parent = Some(owner.id.clone());
        arm.transform.position = [side, 1., 0.];
        clip.insert_key(
            name,
            Keyframe {
                time: 0.,
                transform: arm.transform.clone(),
                interpolation: Interpolation::Linear,
            },
        );
        arms.push(arm);
    }
    scene.entities.push(owner);
    scene.entities.extend(arms);
    let owner = scene.entities.iter_mut().find(|e| e.name == "Boneco");
    owner.unwrap().clips.push(clip);
    let mut h = Headless::new(project, Default::default(), None);
    rest(&mut h, 3);
    h
}

/// [`model`] in the Animação tab with the left arm selected and the cursor at 0.5 s, with
/// Gravar ao mover and, with `mirror`, Espelhar ao vivo on. Never through the switches, which
/// write the person's preferences.
fn animating(mirror: bool) -> Headless {
    let mut h = model();
    h.editor.preferences.record_on_move = true;
    h.editor.preferences.mirror_live = mirror;
    h.editor.select(Some(LEFT.into()));
    h.editor.set_tab(Tab::Studio);
    h.editor.studio.tab = StudioTab::Animation;
    rest(&mut h, 3);
    h.editor.studio.animation.time = 0.5;
    rest(&mut h, 2);
    assert!(h.editor.recording(), "{:?}", h.texts);
    h
}

fn acenar(h: &Headless) -> &Clip {
    let owner = h.editor.studio.owner.as_deref().unwrap();
    &h.editor.scene().entity(owner).unwrap().clips[0]
}

/// The Z angle, in degrees, of the key of `piece` at 0.5 s.
fn angle(h: &Headless, piece: &str) -> Option<f32> {
    let clip = acenar(h);
    let track = clip.tracks.iter().find(|track| track.target == piece)?;
    let mut keys = track.keyframes.iter();
    let key = keys.find(|key| (key.time - 0.5).abs() < SAME_INSTANT)?;
    Some(key.transform.rotation[2].to_degrees())
}

/// The middle of each number on the line of `label`, from the left.
fn fields(h: &Headless, label: &str) -> Vec<Pos2> {
    let line = text_rect(h, label);
    let mut beside: Vec<Pos2> = texts(h)
        .into_iter()
        .filter(|(text, rect, _)| {
            rect.left() > line.right()
                && (rect.center().y - line.center().y).abs() < 4.
                && text.contains(|c: char| c.is_ascii_digit())
        })
        .map(|(_, rect, _)| rect.center())
        .collect();
    beside.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert!(!beside.is_empty(), "no field of {label}: {:?}", h.texts);
    beside
}

/// The middle of the Z field of Rotação: the last of the three numbers of its line.
fn turn_field(h: &Headless) -> Pos2 {
    *fields(h, "Rotação").last().unwrap()
}

/// Clicks the number at `at` and types `text` over it, with no Enter.
fn type_over(h: &mut Headless, at: Pos2, text: &str) {
    h.frame_after(1., vec![Event::PointerMoved(at)]);
    h.frame(vec![h.button(at, true)]);
    h.frame(vec![h.button(at, false)]);
    rest(h, 2);
    for letter in text.chars() {
        h.frame(vec![Event::Text(letter.into())]);
        rest(h, 2);
    }
}

#[test]
fn a_number_of_the_pose_dragged_with_the_mirror_stays_to_the_end() {
    for mirror in [false, true] {
        let mut h = animating(mirror);
        let steps = h.steps().0;
        let at = turn_field(&h);
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![h.button(at, true)]);
        let mut last = 0.;
        for moved in [12., 24., 36., 48.] {
            h.frame(vec![Event::PointerMoved(at + vec2(moved, 0.))]);
            rest(&mut h, 1);
            let turned = angle(&h, LEFT).expect("a key of the arm moved");
            assert!(turned > last + 1., "{mirror} {moved}: {turned} {last}");
            last = turned;
            assert!(h.shows("Quadro-chave"), "{mirror}: {:?}", h.texts);
            let partner = angle(&h, RIGHT);
            if mirror {
                let partner = partner.expect("a key of the other arm");
                assert!((partner + turned).abs() < 0.01, "{partner} {turned}");
            } else {
                assert_eq!(partner, None);
            }
        }
        h.frame(vec![h.button(at + vec2(48., 0.), false)]);
        rest(&mut h, 3);
        assert_eq!(angle(&h, LEFT), Some(last), "{mirror}");
        assert_eq!(h.steps(), (steps + 1, false), "{mirror}");
        // The card of one key, the one of the arm moved.
        assert!(h.shows("Quadro-chave"), "{mirror}: {:?}", h.texts);
        h.key(
            egui::Key::Z,
            egui::Modifiers::COMMAND | egui::Modifiers::CTRL,
        );
        rest(&mut h, 2);
        assert_eq!((angle(&h, LEFT), angle(&h, RIGHT)), (None, None));
    }
}

#[test]
fn a_number_of_two_digits_typed_in_the_pose_reaches_both_sides() {
    let mut h = animating(true);
    let steps = h.steps().0;
    let at = turn_field(&h);
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![h.button(at, true)]);
    h.frame(vec![h.button(at, false)]);
    rest(&mut h, 2);
    for digit in ["4", "5"] {
        h.frame(vec![Event::Text(digit.into())]);
        rest(&mut h, 2);
    }
    h.key(egui::Key::Enter, egui::Modifiers::NONE);
    rest(&mut h, 3);
    let sides = [LEFT, RIGHT].map(|side| angle(&h, side).expect(side));
    assert!((sides[0] - 45.).abs() < 0.01, "{sides:?}");
    assert!((sides[1] + 45.).abs() < 0.01, "{sides:?}");
    assert_eq!(h.steps(), (steps + 1, false));
    // A second number, now in the card of the key: both sides again, in a step of its own.
    let at = turn_field(&h);
    h.frame_after(1., vec![Event::PointerMoved(at)]);
    h.frame(vec![h.button(at, true)]);
    h.frame(vec![Event::PointerMoved(at + vec2(20., 0.))]);
    h.frame(vec![Event::PointerMoved(at + vec2(40., 0.))]);
    h.frame(vec![h.button(at + vec2(40., 0.), false)]);
    rest(&mut h, 3);
    let sides = [LEFT, RIGHT].map(|side| angle(&h, side).expect(side));
    assert!(sides[0] > 50., "{sides:?}");
    assert!((sides[1] + sides[0]).abs() < 0.01, "{sides:?}");
    assert_eq!(h.steps(), (steps + 2, false));
}

/// The instant and the duration are no part of the recording gesture that a field still typed in
/// holds: the next number of the pose does not undo them.
#[test]
fn what_is_typed_between_two_numbers_of_the_pose_stays() {
    let mut h = animating(true);
    let at = turn_field(&h);
    type_over(&mut h, at, "45");
    assert!((angle(&h, LEFT).unwrap() - 45.).abs() < 0.01);
    let at = fields(&h, "Instante")[0];
    type_over(&mut h, at, "0.7");
    let at = fields(&h, "Duração")[0];
    type_over(&mut h, at, "3");
    let at = fields(&h, "Rotação")[0];
    type_over(&mut h, at, "10");
    h.key(egui::Key::Enter, egui::Modifiers::NONE);
    rest(&mut h, 3);
    let clip = acenar(&h);
    assert_eq!(clip.duration, 3.);
    let keys = |piece: &str| {
        let track = clip.tracks.iter().find(|track| track.target == piece);
        let keys = track.unwrap().keyframes.iter().skip(1);
        keys.map(|key| {
            let turn = key.transform.rotation.map(|turn| turn.to_degrees().round());
            ((key.time * 100.).round(), turn)
        })
        .collect::<Vec<_>>()
    };
    assert_eq!(keys(LEFT), [(70., [10., 0., 45.])]);
    // The other arm follows the second number at the key's new instant.
    assert_eq!(keys(RIGHT).last(), Some(&(70., [10., 0., -45.])));
    assert!((h.editor.studio.animation.time - 0.7).abs() < 1e-3);
}

/// With the Pose-base showing, a number of the card of the key that is the one at rest is
/// written too.
#[test]
fn a_key_takes_the_number_at_rest_with_the_pose_base_showing() {
    let mut h = animating(true);
    let at = turn_field(&h);
    type_over(&mut h, at, "45");
    h.key(egui::Key::Enter, egui::Modifiers::NONE);
    rest(&mut h, 3);
    h.editor.studio.animation.preview = false;
    rest(&mut h, 2);
    assert!(h.shows("Quadro-chave"), "{:?}", h.texts);
    let at = turn_field(&h);
    type_over(&mut h, at, "0");
    h.key(egui::Key::Enter, egui::Modifiers::NONE);
    rest(&mut h, 3);
    for side in [LEFT, RIGHT] {
        let turn = angle(&h, side).expect(side);
        assert!(turn.abs() < 0.01, "{side} {turn}");
    }
}

/// The angles of a key are wound to its track, a whole turn away from the ones on screen: a
/// number changed in its card adds only what it changed.
#[test]
fn a_key_wound_a_whole_turn_keeps_its_turn_in_the_card() {
    for preview in [false, true] {
        edit_a_wound_key(preview);
    }
}

/// Without the `preview` the piece is on screen at rest, away from its key.
fn edit_a_wound_key(preview: bool) {
    let mut h = animating(true);
    h.editor.studio.animation.preview = preview;
    let owner = h.editor.studio.owner.clone().unwrap();
    let clip = &mut h.editor.scene_mut().entity_mut(&owner).unwrap().clips[0];
    for arm in [LEFT, RIGHT] {
        let track = clip.tracks.iter_mut().find(|track| track.target == arm);
        let mut key = track.unwrap().keyframes[0].clone();
        key.time = 0.5;
        if arm == LEFT {
            key.transform.rotation[2] = 370_f32.to_radians();
        }
        clip.insert_key(arm, key);
    }
    rest(&mut h, 2);
    let mut key = {
        let clip = acenar(&h);
        let track = clip.tracks.iter().find(|track| track.target == LEFT);
        track.unwrap().keyframes[1].transform.clone()
    };
    for more in [5_f32, 3.] {
        let mut edited = key.clone();
        edited.rotation[2] += more.to_radians();
        h.editor.pose_animation_key(LEFT, &key, edited);
        let clip = acenar(&h);
        let track = clip.tracks.iter().find(|track| track.target == LEFT);
        key = track.unwrap().keyframes[1].transform.clone();
    }
    let left = angle(&h, LEFT).unwrap();
    assert!((left - 378.).abs() < 0.01, "{preview} {left}");
    let right = angle(&h, RIGHT).unwrap();
    assert!((right + 18.).abs() < 0.01, "{right}");
}

#[test]
fn the_zoom_of_the_timeline_never_covers_the_tabs() {
    let mut h = animating(false);
    // In a small window, with the Propriedades beside the timeline.
    h.editor.compact_panel = CompactPanel::Properties;
    let mut left_out = 0;
    for width in [1440., 920., 760., 575., 500., 450., 400.] {
        resize(&mut h, width, 600.);
        let tabs = text_rect(&h, "Avisos");
        for name in ["Ajustar", "Aproximar", "Afastar"] {
            match h.control(name) {
                Some(button) => assert!(button.left() > tabs.right(), "{width} {name}"),
                None => left_out += 1,
            }
        }
        if width == 1440. {
            assert_eq!(left_out, 0);
        }
    }
    assert!(left_out > 0, "some window has no room for the three");
}

#[test]
fn a_long_scene_name_keeps_to_the_hierarchy() {
    let mut h = model();
    for (width, tab) in [1440., 920., 766., 575.]
        .into_iter()
        .flat_map(|width| [(width, Tab::Scene), (width, Tab::Studio)])
    {
        h.editor.select(Some(LEFT.into()));
        h.editor.set_tab(tab);
        resize(&mut h, width, 600.);
        let panel = h.editor.hierarchy_ui.rect.expect("the panel");
        assert_eq!(panel.left(), 0.);
        let view = h.editor.context.available_rect();
        assert!(
            (view.left() - panel.right()).abs() < 1.,
            "{width} {view:?} {panel:?}"
        );
        if tab == Tab::Scene {
            for name in ["Criar cena", "Ações da cena"] {
                let button = h.control(name).expect(name);
                assert!(
                    button.right() <= panel.right() - 4.,
                    "{width} {name}: {button:?} {panel:?}"
                );
            }
        } else {
            let name = texts(&h)
                .into_iter()
                .find(|(text, rect, _)| text == LEFT && rect.bottom() < 160.);
            let (_, name, _) = name.expect("the piece after the scene");
            assert!(name.right() <= panel.right(), "{width}: {name:?} {panel:?}");
        }
    }
}

#[test]
fn a_scene_name_cut_short_shows_whole_when_pointed_at() {
    for (name, cut) in [
        ("Corredor da escalada", true),
        (LONG, true),
        ("Pista", false),
    ] {
        for width in [920., 1440.] {
            let mut h = model();
            h.editor.scene_mut().name = name.into();
            resize(&mut h, width, 600.);
            let full = format!("{name} · 3D");
            let plus = h.control("Criar cena").expect("Criar cena");
            // The texts laid out whole: the one cut short, and its tooltip.
            let shown = |h: &Headless| {
                let texts = texts(h).into_iter().filter(|(text, ..)| *text == full);
                texts.map(|(_, rect, _)| rect).collect::<Vec<_>>()
            };
            let before = shown(&h);
            let picker = before.iter().find(|rect| rect.right() < plus.left());
            let picker = picker.expect("the name of the scene").center();
            h.frame(vec![Event::PointerMoved(picker)]);
            for _ in 0..4 {
                h.frame_after(1., Vec::new());
            }
            let more = shown(&h).len() - before.len();
            assert_eq!(more, usize::from(cut), "{width} {name}");
        }
    }
}

/// The title of a dialog's header `width` points wide, whether it is cut short, and its X.
fn header(
    width: f32,
    title: &str,
    draw: impl Fn(&mut egui::Ui, &str) -> bool,
) -> (Rect, bool, Rect) {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx);
    let _ = crate::icons::qa_controls(&ctx);
    let mut found = None;
    for _ in 0..3 {
        let mut close = None;
        let output = ctx.run(Default::default(), |ctx| {
            egui::Area::new("dialog".into())
                .fixed_pos(pos2(20., 20.))
                .show(ctx, |ui| {
                    ui.set_width(width);
                    draw(ui, title);
                });
            close = crate::icons::qa_controls(ctx)
                .into_iter()
                .find(|(name, _)| name == "Fechar");
        });
        let text = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((
                text.galley.rect.translate(text.pos.to_vec2()),
                text.galley.elided,
            )),
            _ => None,
        });
        found = text.zip(close);
    }
    let ((title, cut), (_, close)) = found.expect("the title and the X");
    (title, cut, close)
}

#[test]
fn the_title_of_a_dialog_never_runs_under_its_x() {
    // A title that fits stays where it was before a long one could be cut.
    let plain = |ui: &mut egui::Ui, title: &str| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(title).font(crate::theme::medium(15.)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::icons::small(ui, crate::icons::Icon::Close, "Fechar", 26.).clicked()
            })
            .inner
        })
        .inner
    };
    let short = "Novo projeto";
    let long = format!("Não é possível excluir “{}”", "nome comprido".repeat(5));
    for width in [460., 160.] {
        let now = header(width, short, crate::widgets::dialog_header);
        assert_eq!(now, header(width, short, plain), "{width}");
        let (title, cut, close) = header(width, &long, crate::widgets::dialog_header);
        assert!(cut && title.right() <= close.left(), "{title:?} {close:?}");
        assert_eq!(close, now.2, "{width}");
    }
}

#[test]
fn the_panels_take_back_the_width_a_small_window_took() {
    let mut h = model();
    let ids = ["hierarchy", "properties"];
    resize(&mut h, 1440., 900.);
    let first = ids.map(|id| panel_width(&h, id));
    // A small window shows one of them at a time.
    resize(&mut h, 575., 375.);
    h.editor.compact_panel = CompactPanel::Properties;
    rest(&mut h, 3);
    let small = ids.map(|id| panel_width(&h, id));
    for index in 0..2 {
        assert!(small[index] < first[index] - 20., "{first:?} {small:?}");
    }
    resize(&mut h, 1440., 900.);
    assert_eq!(ids.map(|id| panel_width(&h, id)), first);
    // Dragged, a panel takes that width back.
    let edge = pos2(1440. - first[1], 500.);
    h.frame(vec![Event::PointerMoved(edge)]);
    h.frame(vec![h.button(edge, true)]);
    h.frame(vec![Event::PointerMoved(edge - vec2(40., 0.))]);
    rest(&mut h, 1);
    h.frame(vec![h.button(edge - vec2(40., 0.), false)]);
    rest(&mut h, 2);
    let dragged = panel_width(&h, "properties");
    assert!((dragged - first[1] - 40.).abs() < 2., "{dragged} {first:?}");
    resize(&mut h, 575., 375.);
    assert!(panel_width(&h, "properties") < dragged - 20.);
    resize(&mut h, 1440., 900.);
    assert_eq!(panel_width(&h, "properties"), dragged);
}

#[test]
fn the_cards_of_the_project_keep_to_a_narrow_panel() {
    let mut project = oxy_core::editing::blank_project("OXY Parkour", SceneKind::ThreeD).unwrap();
    project.scenes[0].name = "Pista".into();
    let mut second = project.scenes[0].clone();
    second.id = new_id();
    project.scenes.push(second);
    for index in 0..11 {
        project.assets.push(Asset {
            id: format!("som{index}"),
            name: format!("Som {index}"),
            path: format!("Som {index}.wav"),
            kind: AssetKind::Audio,
            model: None,
        });
    }
    for width in [1440., 920., 800., 760.] {
        let mut h = Headless::new(project.clone(), Default::default(), None);
        h.window = vec2(width, 700.);
        h.editor.compact_panel = CompactPanel::Properties;
        rest(&mut h, 4);
        let panel = width - panel_width(&h, "properties");
        let mut inside = 0;
        for (text, rect, clip) in texts(&h) {
            if rect.left() < panel || !(80. ..670.).contains(&rect.top()) || !clip.intersects(rect)
            {
                continue;
            }
            assert!(
                rect.intersect(clip).right() <= width - 8.,
                "{width} {text}: {rect:?}"
            );
            inside += 1;
        }
        assert!(inside > 8, "{width}: {:?}", h.texts);
        assert!(h.shows("2 cenas · 11 recursos"), "{width}");
    }
}

#[test]
fn the_import_button_never_covers_the_tabs() {
    let root = std::env::temp_dir().join(format!("oxy-importar-{}", new_id()));
    std::fs::create_dir_all(root.join(LONG)).unwrap();
    let mut project = oxy_core::editing::blank_project("Pastas", SceneKind::ThreeD).unwrap();
    project.layout = Layout::Tree;
    let path = root.join(persistence::PROJECT_FILE);
    let mut h = Headless::new(project, Default::default(), Some(path));
    h.editor.rebase_scan();
    h.editor
        .open_place(super::library::Place::Folder(LONG.into()));
    h.editor.compact_panel = CompactPanel::Library;
    let mut labels = Vec::new();
    for width in [1440., 920., 800., 600., 450., 400.] {
        resize(&mut h, width, 600.);
        let tabs = text_rect(&h, "Avisos");
        let button = texts(&h)
            .into_iter()
            .find(|(text, ..)| text.starts_with("Importar"));
        let (label, left) = match button {
            Some((text, rect, _)) => (text, rect.left()),
            None => {
                let icon = h.control("Importar…").expect("the icon");
                (String::new(), icon.left())
            }
        };
        assert!(left > tabs.right(), "{width} {label}: {left} {tabs:?}");
        labels.push(label);
    }
    assert_eq!(labels[0], format!("Importar para {LONG}…"));
    assert!(labels[1..3].iter().all(|label| *label != labels[0]));
    // With nothing searched, the button takes the room of the search; a search in use keeps its
    // box, where it is cleared, also once its last letter goes.
    let import = |h: &Headless| {
        let mut texts = texts(h).into_iter();
        let button = texts.find(|(text, ..)| text.starts_with("Importar"));
        button.map_or(String::new(), |(text, ..)| text)
    };
    for (width, label) in [(920., &labels[1]), (600., &labels[3])] {
        resize(&mut h, width, 600.);
        assert!(!h.shows("Buscar no projeto…"), "{width} {:?}", h.texts);
        h.editor.library.search = "porta".into();
        rest(&mut h, 3);
        assert!(import(&h).len() < label.len(), "{width} {}", import(&h));
        let search = text_rect(&h, "porta");
        let tabs = text_rect(&h, "Avisos");
        assert!(search.left() > tabs.right(), "{width} {search:?} {tabs:?}");
        let at = search.center();
        h.frame_after(1., vec![Event::PointerMoved(at)]);
        h.frame(vec![h.button(at, true)]);
        h.frame(vec![h.button(at, false)]);
        h.key(egui::Key::End, egui::Modifiers::NONE);
        for _ in 0..5 {
            h.key(egui::Key::Backspace, egui::Modifiers::NONE);
        }
        rest(&mut h, 2);
        assert_eq!(h.editor.library.search, "");
        assert!(h.keyboard_on_control() && h.shows("Buscar no projeto…"));
        h.frame(vec![Event::Text("x".into())]);
        assert_eq!(h.editor.library.search, "x");
        h.key(egui::Key::Backspace, egui::Modifiers::NONE);
        h.key(egui::Key::Escape, egui::Modifiers::NONE);
        rest(&mut h, 3);
        assert_eq!(&import(&h), label, "{width}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

/// `text`, drawn whole: nothing cuts it.
fn whole(h: &Headless, text: &str) -> Rect {
    let texts = texts(h);
    let found = texts.iter().rev().find(|(drawn, ..)| drawn == text);
    let (_, rect, clip) = found.unwrap_or_else(|| panic!("no {text}: {:?}", h.texts));
    assert!(
        clip.expand(0.5).contains_rect(*rect),
        "{text}: {rect:?} in {clip:?}"
    );
    *rect
}

/// The middle of `text`, clicked.
fn click(h: &mut Headless, text: &str) {
    let at = text_rect(h, text).center();
    h.frame_after(1., vec![Event::PointerMoved(at)]);
    h.frame(vec![h.button(at, true)]);
    h.frame(vec![h.button(at, false)]);
    rest(h, 3);
}

/// The card of a shape shows its buttons whichever shape was opened before it, as wide as the
/// cards of the Properties it covers.
#[test]
fn the_card_of_a_shape_is_whole_after_a_shorter_one() {
    const HINT: &str = "Clicar fora da prévia também aplica uma forma válida.";
    let mut h = model();
    for (width, height) in [(1440., 900.), (1920., 1001.)] {
        resize(&mut h, width, height);
        for shape in [Primitive::Plane, Primitive::BeveledCube] {
            h.editor.create_primitive(shape, "Forma");
            rest(&mut h, 4);
            let hint = whole(&h, HINT);
            let apply = whole(&h, "Aplicar");
            assert!(hint.bottom() <= apply.top(), "{hint:?} {apply:?}");
            let panel = width - panel_width(&h, "properties");
            assert!(hint.left() > panel + 8. && apply.right() < width - 8.);
            if shape == Primitive::BeveledCube {
                whole(&h, "Segmentos do chanfro");
            }
            h.key(egui::Key::Escape, egui::Modifiers::NONE);
            assert!(!h.shape_card());
        }
    }
}

#[test]
fn the_card_of_the_vertex_snap_fits_the_properties() {
    let mut h = model();
    let owner = h.editor.scene().entities[0].id.clone();
    h.editor.select(Some(owner));
    h.editor.set_tab(Tab::Studio);
    h.editor.studio.tab = StudioTab::Model;
    rest(&mut h, 3);
    h.editor.select(Some(LEFT.into()));
    rest(&mut h, 3);
    for width in [1440., 1920.] {
        resize(&mut h, width, 1001.);
        h.key(egui::Key::V, egui::Modifiers::SHIFT);
        rest(&mut h, 3);
        let title = whole(&h, "Ajuste");
        let header = whole(&h, "PROPRIEDADES");
        assert!(header.bottom() < title.top(), "{header:?} {title:?}");
        let choices = ["Mover", "Escalar X", "Escalar Y", "Escalar Z"];
        let [.., last] = choices.map(|text| {
            let rect = whole(&h, text);
            assert!(
                rect.left() > width - panel_width(&h, "properties"),
                "{text}"
            );
            rect
        });
        let apply = whole(&h, "Aplicar");
        assert!(last.right().max(apply.right()) < width - 8.);
        click(&mut h, "Escalar Z");
        assert!(h.shows("Ajuste"));
        assert!(h.texts.iter().any(|t| t.starts_with("Escala só no eixo")));
        h.key(egui::Key::Escape, egui::Modifiers::NONE);
        rest(&mut h, 2);
        assert!(!h.shows("Ajuste"));
    }
}

/// The row Bloqueia of a character's body ends inside its card.
#[test]
fn what_a_body_blocks_fits_its_card() {
    let mut h = model();
    let id = h.editor.scene().entities[0].id.clone();
    let body = oxy_core::character::CharacterConfig::default();
    h.editor.scene_mut().entity_mut(&id).unwrap().character3d = Some(body);
    h.editor.select(Some(id));
    h.window = vec2(1920., 1600.);
    rest(&mut h, 4);
    if !h.shows("Corpo de movimento") {
        click(&mut h, "Personagem 3D");
    }
    click(&mut h, "Corpo de movimento");
    assert!(h.shows("Bloqueia") && h.shows("Câmera"), "{:?}", h.texts);
    // With the scroll bar of a shorter window too, the card ends where the others do.
    for height in [1600., 1001., 700.] {
        resize(&mut h, 1920., height);
        let cards: Vec<f32> = h
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.stroke.color == crate::theme::CARD_BORDER
                        && rect.rect.left() > 1600. =>
                {
                    Some(rect.rect.right())
                }
                _ => None,
            })
            .collect();
        assert!(cards.len() > 1, "{height}");
        let [least, most] = [f32::min, f32::max].map(|f| cards.iter().copied().reduce(f).unwrap());
        assert!(most - least < 0.5, "{height}: {cards:?}");
    }
}

#[test]
fn a_long_track_name_ends_in_an_ellipsis() {
    let mut h = animating(false);
    let name = "Braço direito com a pintura e o pivô no ombro";
    h.editor.scene_mut().entity_mut(LEFT).unwrap().name = name.into();
    rest(&mut h, 3);
    let track = h
        .control(&format!("Expandir trilha {name}"))
        .expect("the track");
    let mut cut = None;
    for clipped in &h.shapes {
        if let egui::Shape::Text(text) = &clipped.shape
            && text.galley.text() == name
            && (text.pos.y - track.center().y).abs() < 14.
            && text.pos.x > track.right()
            && text.pos.x < track.right() + 40.
        {
            let right = text.pos.x + text.galley.size().x;
            cut = Some((text.galley.elided, right <= clipped.clip_rect.right() + 0.5));
        }
    }
    assert_eq!(cut, Some((true, true)));
}

#[test]
fn the_status_line_names_the_selection_without_a_gender() {
    let mut h = model();
    h.editor.select(Some(LEFT.into()));
    assert_eq!(h.editor.model_status().1, format!("Selecionado: {LEFT}"));
    h.editor.selection.ids = vec![LEFT.into(), RIGHT.into()];
    assert_eq!(h.editor.model_status().1, "2 objetos selecionados");
    // The bar at the bottom says the same.
    rest(&mut h, 3);
    let told = |text: &&String| text.as_str() == "2 objetos selecionados";
    assert!(h.texts.iter().filter(told).count() >= 2, "{:?}", h.texts);
    assert!(!h.texts.iter().any(|text| text.starts_with("Selecionado:")));
}

/// An attribute that is off shows a box with an outline: its label says "Verdadeiro" either way.
#[test]
fn an_attribute_that_is_off_shows_its_empty_box() {
    for (on, outlined) in [(false, true), (true, false)] {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut value = Value::Bool(on);
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::value_editors::value_editor(ui, &mut value, &[], &[], "Aberta");
            });
        });
        let outline = output.shapes.iter().any(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) => {
                rect.stroke.width > 0. && rect.stroke.color == crate::theme::TEXT_MUTED
            }
            _ => false,
        });
        assert_eq!(outline, outlined, "{on}");
    }
}

/// The notice that asks for the larger copy leaves when no card waits for it.
#[test]
fn the_notice_of_the_larger_copy_goes_with_its_card() {
    const ASKED: &str = "Autorize a cópia ampliada da textura";
    let mut h = model();
    h.editor.select(Some(LEFT.into()));
    h.editor.set_tab(Tab::Studio);
    h.editor.studio.tab = StudioTab::Model;
    h.editor
        .warn(format!("{ASKED} nas propriedades ou pressione Esc."));
    rest(&mut h, 4);
    let shown = h.texts.iter().any(|text| text.starts_with(ASKED));
    assert!(!shown, "{:?}", h.texts);
}

/// The hint under the palette is whole the first time the popup opens, and once the palette
/// grows with it open.
#[test]
fn the_popup_of_the_colours_shows_its_last_line() {
    const HINT: &str = "Arraste para fora para tirar da paleta.";
    let mut h = model();
    let part = h.editor.scene_mut().entity_mut(LEFT).unwrap();
    part.material.texture = Some("pele".into());
    h.editor.state.project.assets.push(Asset {
        id: "pele".into(),
        name: "Pele".into(),
        path: "Pele.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    let pixels = oxy_core::painting::PaintImage::new(16, 16, [90, 120, 200, 255]).unwrap();
    h.editor.state.images.insert("pele".into(), pixels);
    h.editor.select(Some(LEFT.into()));
    h.editor.set_tab(Tab::Studio);
    h.editor.studio.tab = StudioTab::Paint;
    resize(&mut h, 1920., 1001.);
    let at = h.control("Cor do pincel").expect("the colours").center();
    h.frame_after(1., vec![Event::PointerMoved(at)]);
    h.frame(vec![h.button(at, true)]);
    h.frame(vec![h.button(at, false)]);
    for rows in [0, 1, 4] {
        h.editor.state.project.palette = (0..rows * 8).map(|i| [i as u8, 9, 9, 255]).collect();
        rest(&mut h, 4);
        let last = h.texts.iter().find(|text| text.contains(HINT)).cloned();
        whole(&h, &last.unwrap_or_else(|| panic!("{rows}: {:?}", h.texts)));
    }
}

/// "Escolher imagem…" ends where the other rows of Visualização do.
#[test]
fn the_button_of_the_reference_picture_is_as_wide_as_the_menu_rows() {
    let mut h = model();
    h.editor.set_tab(Tab::Studio);
    h.editor.studio.tab = StudioTab::Model;
    resize(&mut h, 1920., 1001.);
    // In a ready-made view, where the button works.
    h.editor.camera.apply_view(oxy_render::CameraView::Front);
    let at = h.control("Visualização").expect("the menu").center();
    h.frame_after(1., vec![Event::PointerMoved(at)]);
    h.frame(vec![h.button(at, true)]);
    h.frame(vec![h.button(at, false)]);
    rest(&mut h, 3);
    let label = text_rect(&h, "Escolher imagem…");
    let button = h
        .shapes
        .iter()
        .rev()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect)
                if rect.rect.contains_rect(label) && rect.rect.height() < 30. =>
            {
                Some(rect.rect)
            }
            _ => None,
        });
    let button = button.expect("the button");
    let views = text_rect(&h, "IMAGEM DE REFERÊNCIA").left();
    assert!((button.left() - views).abs() < 3., "{button:?} {views}");
    assert!(
        (button.width() - super::viewport_controls::VIEW_MENU_WIDTH).abs() < 3.,
        "{button:?}"
    );
}
