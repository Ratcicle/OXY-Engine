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

/// The middle of the Z field of Rotação: the last of the three numbers of its line.
fn turn_field(h: &Headless) -> Pos2 {
    let line = text_rect(h, "Rotação");
    let texts = texts(h);
    let beside = texts.iter().filter(|(_, rect, _)| {
        rect.left() > line.right() && (rect.center().y - line.center().y).abs() < 4.
    });
    let last = beside.max_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    last.unwrap_or_else(|| panic!("no field: {:?}", h.texts))
        .1
        .center()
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
    std::fs::remove_dir_all(root).unwrap();
}
