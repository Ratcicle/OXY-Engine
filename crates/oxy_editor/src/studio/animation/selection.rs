//! What clicks, boxes and the hierarchy do to the keys selected on the timeline, and the sums
//! behind dragging and stretching them. Nothing here draws.
use super::view::Mapping;
use egui::{Modifiers, Rangef, Rect};
use oxy_core::{
    animation::{
        Clip, SAME_INSTANT,
        keys::{FRAME, KeySelection, select_box},
    },
    document::{Id, Scene},
};

/// How a click or a box joins what was selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Join {
    /// Only what was clicked (a plain click).
    Replace,
    /// What was clicked too (Shift).
    Add,
    /// What was clicked changes side (Ctrl).
    Toggle,
}

impl Join {
    pub(crate) fn of(modifiers: Modifiers) -> Self {
        if modifiers.ctrl || modifiers.command {
            Self::Toggle
        } else if modifiers.shift {
            Self::Add
        } else {
            Self::Replace
        }
    }
    /// `selection` once `clicked` joins it.
    pub(crate) fn apply(self, selection: &mut KeySelection, clicked: &KeySelection) {
        match self {
            Self::Replace => *selection = clicked.clone(),
            Self::Add => selection.add(clicked),
            Self::Toggle => selection.toggle(clicked),
        }
    }
    /// Whether the hierarchy follows: a plain click on a key selects its piece there; Shift
    /// and Ctrl leave the hierarchy as it is.
    pub(crate) fn selects_piece(self) -> bool {
        self == Self::Replace
    }
}

/// A row of the timeline as a box sees it: its height and the piece whose keys it shows (None
/// for the lane of the events).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub y: Rangef,
    pub target: Option<Id>,
}

/// The keys and events a box drawn over `rows` takes, before it joins the selection.
pub(crate) fn boxed(
    clip: &Clip,
    scene: &Scene,
    owner: &str,
    rows: &[Row],
    area: Rect,
    mapping: &Mapping,
) -> KeySelection {
    let covered: Vec<&Row> = rows
        .iter()
        .filter(|row| row.y.max >= area.top() && row.y.min <= area.bottom())
        .collect();
    let mut targets: Vec<Id> = covered.iter().filter_map(|r| r.target.clone()).collect();
    targets.dedup();
    let events = covered.iter().any(|r| r.target.is_none());
    let from = mapping.raw_time(area.left());
    let to = mapping.raw_time(area.right());
    select_box(clip, scene, owner, &targets, events, from, to)
}

/// What selecting `selected` in the hierarchy (or through anything other than the timeline)
/// does to the keys: only those of that piece stay, and with none left (or no piece) nothing is
/// selected. A plain click on a key selects its piece, so that key stays. `seen` is the piece the
/// rule last saw; nothing changes while it stays the same.
pub(crate) fn follow_hierarchy(
    selection: &mut KeySelection,
    seen: &mut Option<Option<Id>>,
    selected: Option<&Id>,
) {
    if seen.as_ref().is_some_and(|seen| seen.as_ref() == selected) {
        return;
    }
    *seen = Some(selected.cloned());
    match selected {
        Some(piece) => selection.retain_piece(piece),
        None => *selection = KeySelection::default(),
    }
    if selection.is_empty() {
        *selection = KeySelection::default();
    }
}

/// How far a drag that began at `origin` and is at `pointer` (both along the lanes) moves the
/// keys, in seconds before any snapping.
pub(crate) fn drag_seconds(mapping: &Mapping, origin: f32, pointer: f32) -> f32 {
    mapping.seconds(pointer - origin)
}

/// The end of the selection a handle stretches from: the handle of the start pulls around the
/// end, and the other way round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    Start,
    End,
}

impl Handle {
    /// The QA name of the handle.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Start => "Esticar pelo início",
            Self::End => "Esticar pelo fim",
        }
    }
    /// The time the stretch turns around and the time of the end being dragged.
    pub(crate) fn ends(self, (first, last): (f32, f32)) -> (f32, f32) {
        match self {
            Self::Start => (last, first),
            Self::End => (first, last),
        }
    }
}

/// Whether a selection spanning `span` shows the handles: two keys or more, a frame apart at
/// least (a column has no length to stretch).
pub(crate) fn stretchable(selection: &KeySelection, span: Option<(f32, f32)>) -> bool {
    selection.key_count() >= 2 && span.is_some_and(|(a, b)| b - a >= FRAME - SAME_INSTANT)
}

/// The factor a handle dragged to `pointer` stretches by, around `pivot`, when it began at
/// `grabbed`; None where it would fold the selection over its pivot.
pub(crate) fn stretch_factor(pivot: f32, grabbed: f32, pointer: f32) -> Option<f32> {
    let factor = (pointer - pivot) / (grabbed - pivot);
    (factor.is_finite() && factor > 0.).then(|| factor.min(100.))
}

/// The percentage shown beside the cursor's label while stretching.
pub(crate) fn percent(factor: f32) -> String {
    format!("{:.0}%", factor * 100.)
}

#[cfg(test)]
mod tests {
    use super::super::view::TimelineView;
    use super::*;
    use oxy_core::{
        animation::{Interpolation, Keyframe},
        document::{Entity, Primitive, SceneKind, Transform},
    };

    /// A model with two arms, each with keys at 0, 0.5 and 1.
    fn rig() -> (Scene, Clip, Id, Id, Id) {
        let mut scene = Scene::new("Oficina", SceneKind::ThreeD);
        let root = Entity::new("Boneco", None);
        let mut left = Entity::new("Braço Esq", Some(Primitive::Cube));
        left.parent = Some(root.id.clone());
        let mut right = Entity::new("Braço Dir", Some(Primitive::Cube));
        right.parent = Some(root.id.clone());
        let ids = (root.id.clone(), left.id.clone(), right.id.clone());
        scene.entities = vec![root, left, right];
        let mut clip = Clip::new("Andar");
        for target in [&ids.1, &ids.2] {
            for time in [0., 0.5, 1.] {
                clip.insert_key(
                    target,
                    Keyframe {
                        time,
                        transform: Transform::default(),
                        interpolation: Interpolation::Linear,
                    },
                );
            }
        }
        (scene, clip, ids.0, ids.1, ids.2)
    }

    #[test]
    fn clicks_replace_add_and_toggle() {
        let a = KeySelection::key("a", 0.5);
        let b = KeySelection::key("b", 0.25);
        let mut selection = KeySelection::default();
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        assert_eq!(Join::of(Modifiers::NONE), Join::Replace);
        assert_eq!(Join::of(Modifiers::SHIFT), Join::Add);
        assert_eq!(Join::of(ctrl), Join::Toggle);
        assert_eq!(Join::of(ctrl | Modifiers::SHIFT), Join::Toggle);
        Join::Replace.apply(&mut selection, &a);
        Join::Add.apply(&mut selection, &b);
        assert_eq!(selection.key_count(), 2);
        Join::Toggle.apply(&mut selection, &a);
        assert_eq!(selection, b);
        Join::Toggle.apply(&mut selection, &a);
        assert_eq!(selection.key_count(), 2);
        Join::Replace.apply(&mut selection, &a);
        assert_eq!(selection, a);
        // Only the plain click takes the hierarchy with it.
        assert!(Join::Replace.selects_piece());
        assert!(!Join::Add.selects_piece() && !Join::Toggle.selects_piece());
    }

    #[test]
    fn the_hierarchy_keeps_only_the_keys_of_its_piece() {
        let mut selection = KeySelection::default();
        selection.add(&KeySelection::key("a", 0.));
        selection.add(&KeySelection::key("a", 0.5));
        selection.add(&KeySelection::key("b", 0.5));
        selection.add(&KeySelection::event(0.5, "Impacto"));
        let mut seen = Some(Some("a".to_owned()));
        // The same piece as before: the keys of both pieces and the event stay.
        follow_hierarchy(&mut selection, &mut seen, Some(&"a".to_owned()));
        assert_eq!(selection.key_count(), 3);
        // A plain key click on b selects b in the hierarchy, and that key stays.
        follow_hierarchy(&mut selection, &mut seen, Some(&"b".to_owned()));
        assert_eq!(selection, KeySelection::key("b", 0.5));
        // A piece with no selected key: nothing is selected, as the Pose provisória card wants
        // for Colar quadro.
        follow_hierarchy(&mut selection, &mut seen, Some(&"c".to_owned()));
        assert!(selection.is_empty());
        selection = KeySelection::key("c", 0.);
        follow_hierarchy(&mut selection, &mut seen, None);
        assert!(selection.is_empty());
    }

    #[test]
    fn a_box_takes_the_keys_of_the_rows_it_covers() {
        let (scene, clip, root, left, right) = rig();
        let view = TimelineView::default();
        let mapping = view.mapping(Rangef::new(100., 700.), clip.duration);
        let rows = vec![
            Row {
                y: Rangef::new(0., 28.),
                target: None,
            },
            Row {
                y: Rangef::new(28., 56.),
                target: Some(left.clone()),
            },
            Row {
                y: Rangef::new(56., 84.),
                target: Some(right.clone()),
            },
        ];
        // Across both arms, from 0.4 s to 1 s.
        let area = Rect::from_min_max(egui::pos2(340., 40.), egui::pos2(700., 70.));
        let taken = boxed(&clip, &scene, &root, &rows, area, &mapping);
        assert_eq!(taken.key_count(), 4);
        assert!(taken.contains(&left, 0.5) && taken.contains(&right, 1.));
        assert!(!taken.contains(&left, 0.));
        // Only the first arm's row.
        let area = Rect::from_min_max(egui::pos2(90., 30.), egui::pos2(710., 50.));
        assert_eq!(
            boxed(&clip, &scene, &root, &rows, area, &mapping).key_count(),
            3
        );
        // Shift adds the box and Ctrl turns it over.
        let mut selection = KeySelection::key(&left, 0.);
        Join::Add.apply(&mut selection, &taken);
        assert_eq!(selection.key_count(), 5);
        Join::Toggle.apply(&mut selection, &taken);
        assert_eq!(selection, KeySelection::key(&left, 0.));
    }

    #[test]
    fn drags_move_by_the_pointer_in_seconds_and_handles_stretch_around_the_other_end() {
        let view = TimelineView::default();
        let mapping = view.mapping(Rangef::new(100., 700.), 2.);
        assert!((drag_seconds(&mapping, 400., 460.) - 0.2).abs() < 1e-6);
        assert!((drag_seconds(&mapping, 400., 340.) + 0.2).abs() < 1e-6);
        let span = (0.5, 1.);
        let (pivot, grabbed) = Handle::End.ends(span);
        assert_eq!((pivot, grabbed), (0.5, 1.));
        assert_eq!(stretch_factor(pivot, grabbed, 1.5), Some(2.));
        assert_eq!(stretch_factor(pivot, grabbed, 0.75), Some(0.5));
        assert_eq!(stretch_factor(pivot, grabbed, 0.4), None, "folds over");
        let (pivot, grabbed) = Handle::Start.ends(span);
        assert_eq!((pivot, grabbed), (1., 0.5));
        assert_eq!(stretch_factor(pivot, grabbed, 0.), Some(2.));
        assert_eq!(stretch_factor(1., 1., 2.), None, "no length");
        assert_eq!(percent(1.5), "150%");
        let mut two = KeySelection::key("a", 0.5);
        assert!(!stretchable(&two, Some((0.5, 0.5))));
        two.add(&KeySelection::key("b", 0.5));
        assert!(!stretchable(&two, Some((0.5, 0.5))), "a column");
        assert!(stretchable(&two, Some((0.5, 0.5 + FRAME))));
        assert_eq!(Handle::Start.label(), "Esticar pelo início");
    }
}
