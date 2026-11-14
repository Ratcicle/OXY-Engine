//! What a click selects on the image, by island, by face or by point, and how a selection
//! made in one of these modes reads in another.
use oxy_core::geometry::{
    ComponentId, EditableMesh,
    uv::{self, UvCorner, UvPoint, UvRect, UvSelection},
};
use std::collections::HashSet;

/// What a click on the image selects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum UvMode {
    /// The faces joined on the image, together.
    #[default]
    Island,
    /// One face, which an edit takes off its neighbours.
    Face,
    /// A point: the corners that share a vertex and a place on the image.
    Point,
}
impl UvMode {
    /// The modes in the order of the Studio's first row, with their names.
    pub(crate) const ALL: [(Self, &'static str); 3] = [
        (Self::Island, "Ilha"),
        (Self::Face, "Face"),
        (Self::Point, "Ponto"),
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Island => "Ilha",
            Self::Face => "Face",
            Self::Point => "Ponto",
        }
    }
}

/// How a click or a box changes what is selected, by the keys held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Combine {
    /// Alone: what was selected gives way.
    Replace,
    /// Shift.
    Add,
    /// Ctrl.
    Toggle,
}
impl Combine {
    pub(crate) fn of(modifiers: egui::Modifiers) -> Self {
        if modifiers.ctrl || modifiers.command {
            Self::Toggle
        } else if modifiers.shift {
            Self::Add
        } else {
            Self::Replace
        }
    }
}

/// `current` after `target` is picked. A toggle takes the target out when all of it was
/// selected, and adds what was missing of it otherwise.
pub(crate) fn combined<T: Copy + PartialEq>(current: &[T], target: &[T], how: Combine) -> Vec<T> {
    let add = || {
        let mut all = current.to_vec();
        for item in target {
            if !all.contains(item) {
                all.push(*item);
            }
        }
        all
    };
    match how {
        Combine::Replace => target.to_vec(),
        Combine::Add => add(),
        Combine::Toggle if includes(current, target) => current
            .iter()
            .copied()
            .filter(|item| !target.contains(item))
            .collect(),
        Combine::Toggle => add(),
    }
}

/// Whether there is a target and all of it is in `current`.
pub(crate) fn includes<T: PartialEq>(current: &[T], target: &[T]) -> bool {
    !target.is_empty() && target.iter().all(|item| current.contains(item))
}

/// A selection of points from any list of corners.
pub(crate) fn corners(mut corners: Vec<UvCorner>) -> UvSelection {
    corners.sort_unstable();
    corners.dedup();
    UvSelection { corners }
}

/// The faces a click on `face` selects in a mode of faces: its whole island, or itself.
pub(crate) fn clicked_faces(
    mesh: &EditableMesh,
    mode: UvMode,
    face: ComponentId,
) -> Vec<ComponentId> {
    match mode {
        UvMode::Island => uv::island_of(mesh, face).map_or_else(Vec::new, |island| island.faces),
        UvMode::Face | UvMode::Point => vec![face],
    }
}

/// The faces of the islands `faces` are in, in the order of the piece.
pub(crate) fn whole_islands(mesh: &EditableMesh, faces: &[ComponentId]) -> Vec<ComponentId> {
    UvSelection::from_islands(mesh, faces).faces(mesh)
}

/// The points of `faces`: their corners and every corner that sits on one of them.
pub(crate) fn points_of_faces(mesh: &EditableMesh, faces: &[ComponentId]) -> UvSelection {
    UvSelection::from_faces(mesh, faces).joined(mesh)
}

/// The faces the selected points stand for in a mode of faces: those with every corner
/// selected. When there is none (a point alone, or two points of one edge), the faces that
/// have a selected corner, so that changing the mode never empties the selection.
pub(crate) fn faces_of_points(mesh: &EditableMesh, points: &UvSelection) -> Vec<ComponentId> {
    let chosen: HashSet<UvCorner> = points.corners.iter().copied().collect();
    let has = |face: ComponentId, corner: usize| chosen.contains(&UvCorner { face, corner });
    let faces = &mesh.data().faces;
    let whole: Vec<ComponentId> = faces
        .iter()
        .filter(|face| (0..face.corners.len()).all(|corner| has(face.id, corner)))
        .map(|face| face.id)
        .collect();
    if !whole.is_empty() {
        return whole;
    }
    faces
        .iter()
        .filter(|face| (0..face.corners.len()).any(|corner| has(face.id, corner)))
        .map(|face| face.id)
        .collect()
}

/// What is selected, as the UV tab keeps it: faces in the modes of faces (the selection of
/// the piece, which Modelagem and Pintura see too) and points in the mode of points.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Picked {
    pub(crate) faces: Vec<ComponentId>,
    pub(crate) points: UvSelection,
}

/// `picked`, made in the mode `from`, as the mode `to` reads it: faces become their islands or
/// their points, and points become the faces they stand for ([`faces_of_points`]). The faces
/// stay selected on the piece while the mode of points has its own selection.
pub(crate) fn converted(mesh: &EditableMesh, from: UvMode, to: UvMode, picked: &Picked) -> Picked {
    // The faces the selection means in the mode it was made in.
    let faces = match from {
        UvMode::Island => whole_islands(mesh, &picked.faces),
        UvMode::Face => picked.faces.clone(),
        UvMode::Point if picked.points.is_empty() => picked.faces.clone(),
        UvMode::Point => faces_of_points(mesh, &picked.points),
    };
    match to {
        UvMode::Island => Picked {
            faces: whole_islands(mesh, &faces),
            points: UvSelection::default(),
        },
        UvMode::Face => Picked {
            faces,
            points: UvSelection::default(),
        },
        UvMode::Point if from == UvMode::Point => picked.clone(),
        UvMode::Point => Picked {
            points: points_of_faces(mesh, &faces),
            faces,
        },
    }
}

/// The corners an edit moves: whole islands, the selected faces alone (they come apart from
/// their neighbours) or the selected points with every corner that sits on them.
pub(crate) fn moved(mesh: &EditableMesh, mode: UvMode, picked: &Picked) -> UvSelection {
    match mode {
        UvMode::Island => UvSelection::from_islands(mesh, &picked.faces),
        UvMode::Face => UvSelection::from_faces(mesh, &picked.faces),
        UvMode::Point => picked.points.joined(mesh),
    }
}

/// The points of `mesh` that have a corner in `selected`, as places in `points`.
pub(crate) fn selected_points(points: &[UvPoint], selected: &UvSelection) -> Vec<usize> {
    points
        .iter()
        .enumerate()
        .filter(|(_, point)| {
            point
                .corners
                .iter()
                .any(|corner| selected.corners.binary_search(corner).is_ok())
        })
        .map(|(index, _)| index)
        .collect()
}

/// How many islands `faces` are in.
pub(crate) fn island_count(mesh: &EditableMesh, faces: &[ComponentId]) -> usize {
    if faces.is_empty() {
        return 0;
    }
    let wanted: HashSet<ComponentId> = faces.iter().copied().collect();
    uv::islands(mesh)
        .iter()
        .filter(|island| island.faces.iter().any(|face| wanted.contains(face)))
        .count()
}

/// What is selected on a piece, worked out once for the panel, the status line and the card.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Selected {
    /// The corners an edit moves ([`moved`]).
    pub(crate) moved: UvSelection,
    /// The rectangle of the image around them.
    pub(crate) bounds: Option<UvRect>,
    /// The faces lit on the image, in the modes of faces: whole islands by island.
    pub(crate) faces: Vec<ComponentId>,
    /// How many islands those faces are in.
    pub(crate) islands: usize,
    /// Every point of the piece, in the mode of points, and the selected ones as places there.
    pub(crate) points: Vec<UvPoint>,
    pub(crate) chosen: Vec<usize>,
}
impl Selected {
    pub(crate) fn of(mesh: &EditableMesh, mode: UvMode, picked: &Picked) -> Self {
        let moved = moved(mesh, mode, picked);
        let faces = match mode {
            UvMode::Island | UvMode::Face => moved.faces(mesh),
            UvMode::Point => Vec::new(),
        };
        let (points, chosen) = if mode == UvMode::Point {
            let points = uv::points(mesh);
            let chosen = selected_points(&points, &picked.points);
            (points, chosen)
        } else {
            Default::default()
        };
        Self {
            bounds: uv::bounds(mesh, &moved),
            islands: island_count(mesh, &faces),
            moved,
            faces,
            points,
            chosen,
        }
    }
    /// Whether there is nothing for an edit to move.
    pub(crate) fn is_empty(&self) -> bool {
        self.moved.is_empty()
    }
    /// Whether the box with its handles goes around the selection: around faces always, and
    /// around two points or more. A point alone is just dragged.
    pub(crate) fn boxed(&self, mode: UvMode) -> bool {
        match mode {
            UvMode::Point => self.chosen.len() >= 2,
            UvMode::Island | UvMode::Face => !self.faces.is_empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::{
        document::Primitive,
        geometry::primitives::{self, Parameters},
    };

    fn cube() -> EditableMesh {
        primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap()
    }
    fn faces(mesh: &EditableMesh) -> Vec<ComponentId> {
        mesh.data().faces.iter().map(|face| face.id).collect()
    }
    /// The island of the cube's atlas with more than one face, and a face alone on the image.
    fn strip_and_single(mesh: &EditableMesh) -> (Vec<ComponentId>, ComponentId) {
        let islands = uv::islands(mesh);
        let strip = islands
            .iter()
            .find(|island| island.faces.len() > 1)
            .unwrap();
        let single = islands
            .iter()
            .find(|island| island.faces.len() == 1)
            .unwrap();
        (strip.faces.clone(), single.faces[0])
    }

    #[test]
    fn the_keys_held_say_how_a_click_changes_the_selection() {
        use egui::Modifiers;
        assert_eq!(Combine::of(Modifiers::NONE), Combine::Replace);
        assert_eq!(Combine::of(Modifiers::SHIFT), Combine::Add);
        assert_eq!(Combine::of(Modifiers::CTRL), Combine::Toggle);
        assert_eq!(Combine::of(Modifiers::COMMAND), Combine::Toggle);
        assert_eq!(
            Combine::of(Modifiers::CTRL | Modifiers::SHIFT),
            Combine::Toggle
        );

        assert_eq!(combined(&[1, 2], &[3], Combine::Replace), [3]);
        assert_eq!(combined(&[1, 2], &[], Combine::Replace), [0; 0]);
        assert_eq!(combined(&[1, 2], &[2, 3], Combine::Add), [1, 2, 3]);
        // A toggle takes out what was wholly selected, and completes what was not.
        assert_eq!(combined(&[1, 2, 3], &[2, 3], Combine::Toggle), [1]);
        assert_eq!(combined(&[1, 2], &[2, 3], Combine::Toggle), [1, 2, 3]);
        assert_eq!(combined(&[1, 2], &[], Combine::Toggle), [1, 2]);
        assert!(includes(&[1, 2, 3], &[3, 1]) && !includes(&[1, 2], &[2, 3]));
        assert!(!includes(&[1, 2], &[] as &[i32]));
    }

    #[test]
    fn a_click_takes_the_island_or_the_face() {
        let mesh = cube();
        let (strip, single) = strip_and_single(&mesh);
        assert_eq!(strip.len(), 3);
        assert_eq!(clicked_faces(&mesh, UvMode::Island, strip[1]), strip);
        assert_eq!(clicked_faces(&mesh, UvMode::Face, strip[1]), [strip[1]]);
        assert_eq!(clicked_faces(&mesh, UvMode::Island, single), [single]);
        assert!(clicked_faces(&mesh, UvMode::Island, 9_999).is_empty());
        assert_eq!(island_count(&mesh, &strip), 1);
        assert_eq!(island_count(&mesh, &[strip[0], single]), 2);
        assert_eq!(island_count(&mesh, &faces(&mesh)), 4);
        assert_eq!(island_count(&mesh, &[]), 0);
    }

    #[test]
    fn faces_become_their_islands_and_their_points() {
        let mesh = cube();
        let (strip, single) = strip_and_single(&mesh);
        let one = Picked {
            faces: vec![strip[1]],
            points: UvSelection::default(),
        };
        // A face of the strip, read by island, is the whole strip; back by face, it stays so.
        let by_island = converted(&mesh, UvMode::Face, UvMode::Island, &one);
        assert_eq!(by_island.faces, strip);
        assert!(by_island.points.is_empty());
        let back = converted(&mesh, UvMode::Island, UvMode::Face, &by_island);
        assert_eq!(back.faces, strip);
        // A selection of part of an island, as Modelagem may leave it, means the island.
        let from_island = converted(&mesh, UvMode::Island, UvMode::Face, &one);
        assert_eq!(from_island.faces, strip);

        // By point: the four points of the face, and the corners of the neighbours on them.
        let by_point = converted(&mesh, UvMode::Face, UvMode::Point, &one);
        assert_eq!(by_point.faces, [strip[1]], "the piece keeps its faces");
        assert_eq!(by_point.points, points_of_faces(&mesh, &[strip[1]]));
        let points = uv::points(&mesh);
        assert_eq!(selected_points(&points, &by_point.points).len(), 4);
        assert!(
            by_point.points.corners.len() > 4,
            "joined corners come along"
        );
        // A face alone on the image has its four corners and no other.
        let alone = points_of_faces(&mesh, &[single]);
        assert_eq!(alone.corners.len(), 4);
        // What moves: the island, the face alone, or the points with what sits on them.
        assert_eq!(
            moved(&mesh, UvMode::Island, &one),
            UvSelection::from_faces(&mesh, &strip)
        );
        assert_eq!(
            moved(&mesh, UvMode::Face, &one),
            UvSelection::from_faces(&mesh, &[strip[1]])
        );
        assert_eq!(moved(&mesh, UvMode::Point, &by_point), by_point.points);

        // What the panel shows: by island the whole strip is lit, with its box; by face, one.
        let seen = Selected::of(&mesh, UvMode::Island, &one);
        assert_eq!((seen.faces.clone(), seen.islands), (strip.clone(), 1));
        assert!(seen.boxed(UvMode::Island) && seen.points.is_empty());
        let island = uv::island_of(&mesh, strip[0]).unwrap();
        assert_eq!(seen.bounds, Some(island.bounds));
        let seen = Selected::of(&mesh, UvMode::Face, &one);
        assert_eq!(seen.faces, [strip[1]]);
        let both = Picked {
            faces: vec![single, strip[0], 9_999],
            points: UvSelection::default(),
        };
        let seen = Selected::of(&mesh, UvMode::Face, &both);
        assert_eq!(seen.islands, 2);
        assert_eq!(
            seen.faces.len(),
            2,
            "a face the piece does not have is left out"
        );
        let none = Selected::of(&mesh, UvMode::Island, &Picked::default());
        assert!(none.is_empty() && !none.boxed(UvMode::Island) && none.bounds.is_none());
    }

    #[test]
    fn points_become_the_faces_they_stand_for() {
        let mesh = cube();
        let (strip, _) = strip_and_single(&mesh);
        // Every point of a face: that face, and no neighbour, though they share two points.
        let whole = Picked {
            faces: Vec::new(),
            points: points_of_faces(&mesh, &[strip[1]]),
        };
        assert_eq!(faces_of_points(&mesh, &whole.points), [strip[1]]);
        assert_eq!(
            converted(&mesh, UvMode::Point, UvMode::Face, &whole).faces,
            [strip[1]]
        );
        assert_eq!(
            converted(&mesh, UvMode::Point, UvMode::Island, &whole).faces,
            strip
        );
        // One point, on the edge two faces of the strip share: both faces, so nothing is lost.
        let points = uv::points(&mesh);
        let shared = points
            .iter()
            .find(|point| point.corners.len() == 2)
            .expect("A point two faces of the strip share");
        let one = Picked {
            faces: vec![strip[0]],
            points: UvSelection::from_points(std::slice::from_ref(shared)),
        };
        let touched = faces_of_points(&mesh, &one.points);
        assert_eq!(touched.len(), 2);
        assert!(touched.iter().all(|face| strip.contains(face)));
        assert_eq!(
            converted(&mesh, UvMode::Point, UvMode::Face, &one).faces,
            touched
        );
        // With no point selected, the faces of the piece are what the other modes get.
        let none = Picked {
            faces: vec![strip[0]],
            points: UvSelection::default(),
        };
        assert_eq!(
            converted(&mesh, UvMode::Point, UvMode::Face, &none).faces,
            [strip[0]]
        );
        // What the panel shows of one point: no box, and its place among the points.
        let seen = Selected::of(&mesh, UvMode::Point, &one);
        assert_eq!(seen.chosen.len(), 1);
        assert_eq!(seen.points[seen.chosen[0]], *shared);
        assert!(!seen.boxed(UvMode::Point) && !seen.is_empty() && seen.faces.is_empty());
        let size = seen.bounds.unwrap().size();
        assert_eq!(size, glam::Vec2::ZERO, "a point has a place and no size");
        // Every point of a face: four of them, and the box around them.
        let seen = Selected::of(&mesh, UvMode::Point, &whole);
        assert_eq!(seen.chosen.len(), 4);
        assert!(seen.boxed(UvMode::Point));
        // Staying in a mode changes nothing.
        assert_eq!(converted(&mesh, UvMode::Point, UvMode::Point, &one), one);
        assert_eq!(
            corners(vec![
                shared.corners[1],
                shared.corners[0],
                shared.corners[1]
            ]),
            UvSelection::from_points(std::slice::from_ref(shared))
        );
    }
}
