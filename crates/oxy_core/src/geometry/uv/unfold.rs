//! Unfolding by hinges: islands grown face by face, each neighbour turned about the edge it
//! shares with the island until it lies on the plane of the island, as paper is unfolded.
//!
//! Every face stays rigid, at its real size: what unrolls (the walls of an extrusion, a
//! cylinder, a cone, strips along a straight edge) comes out exact, without stretching. A
//! surface curved two ways (a ball) does not lie flat in one piece: it comes out in several
//! islands, each without a face on another.
use super::{
    face_triangles,
    layout::{Group, SAME_PLANE, upright},
};
use crate::geometry::{EditableMesh, Triangle};
use glam::{DVec2, DVec3};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

/// How much the turn at an edge may pass the angle and still be within it, in the cosine: the
/// rounding of the directions of two faces, so a cube's edge of 90Â° is within an angle of 90Â°.
const ANGLE_ROUNDING: f64 = 1e-6;

/// How much, relative to its length, the shared edge of a neighbour may differ from the edge
/// laid in the island and still be one line there: the rounding of a face laid on its plane,
/// far below a pixel.
const HINGE_TOLERANCE: f64 = 1e-5;

/// How deep, relative to the size of two triangles, they must go into one another to lie on
/// one another: a side or a corner they share, laid from two faces, is never an overlap.
const TOUCH: f64 = 1e-6;

/// How much larger, relative to its area, a face must be than another to stand its island up
/// instead (faces of one size differ by the rounding of their corners), and how small a turn
/// is no turn at all.
const SAME_SIZE: f64 = 1e-9;

/// How many cells of the grid a face may cover before it is checked against every face of its
/// island instead: a face far larger than the rest of the piece.
const CELLS_PER_FACE: i64 = 1024;

/// What an unfolding left out, and why: each refused try to join a face through an edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Refused {
    /// The face would lie on a face already in the island.
    pub(super) overlap: usize,
    /// The shared edge has another length on the plane of the face than in the island.
    pub(super) hinge: usize,
    /// The face would close a seam: an edge it shares with a face of the island, which must stay
    /// apart on the image, would be one line there.
    pub(super) seam: usize,
}

/// The islands of an unfolding, and what it left out.
pub(super) struct Unfolding {
    /// In the order of their first face in the piece, as [`super::layout`] lays them out.
    pub(super) groups: Vec<Group>,
    /// The edges two of the faces share that no seam keeps apart: those the unfolding could
    /// join along, at an angle large enough.
    pub(super) free_edges: usize,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "what the tests read to see each check at work")
    )]
    pub(super) refused: Refused,
}

/// A way into a face from a neighbour: the edge they share, where it starts in each, and how
/// much the faces turn there.
#[derive(Clone, Copy)]
struct Hinge {
    /// The neighbour, as a place in the list of faces unfolded.
    other: usize,
    /// The edge, as a place in the piece.
    edge: usize,
    /// The corner the edge starts from in this face and in the neighbour.
    here: usize,
    there: usize,
    /// One minus the cosine of the turn, as bits: the order of growth.
    turn: u64,
}

/// The faces at `places` in the piece, in its order, unfolded into islands. A neighbour joins
/// an island through an edge they share when:
///
/// - the edge is not in `seams` (places of edges in the piece) and both faces lie on a plane
///   (a folded face is an island of its own, laid on the plane it is closest to, as
///   [`super::auto_layout`] lays it);
/// - the two faces run along it in opposite directions: a face whose corners run the same way
///   as its neighbour's faces the other side, and would lie mirrored;
/// - the faces turn there by `angle` (in radians) or less; under a degree always, as the
///   faces [`super::auto_layout`] takes for one plane;
/// - turned about the edge onto the plane of the island, the edge is the line already laid,
///   both ends within [`HINGE_TOLERANCE`] of it;
/// - it lies on no face of the island: they may share sides and corners, never area
///   (triangles tested against one another, through a grid of the size of the faces);
/// - it closes no seam: no edge in `seams` it shares with a face of the island would be one
///   line on the image.
///
/// Other edges a face shares with the island are joined where their ends meet, and stay apart
/// where they do not: a cylinder opens along one line, the last of its walls joined to the one
/// before it and not to the first.
///
/// Growth: each island starts from the first face in the order of the piece that is in none,
/// laid upright as [`super::auto_layout`] lays a face (a wall with its top up, a floor as seen
/// from above). It then takes, of all the ways in from the faces it has, the one that turns
/// least, the earlier face in the order of the piece and then the earlier edge first; a way
/// refused is dropped, and the face may still join through another edge. When none is left,
/// the island is turned so that its largest face stands upright instead (see [`stand_up`]),
/// and the next island starts. The same piece always gives the same islands, to the bit; the
/// order of the faces in the piece can change them.
///
/// The cost is a heap of the ways in, at most two for each edge, and for each try the faces of
/// the island in the cells the face covers: about linear in the faces.
pub(super) fn unfold(
    mesh: &EditableMesh,
    places: &[usize],
    angle: f64,
    seams: &HashSet<usize>,
) -> Unfolding {
    let prepared = mesh.prepared();
    let data = mesh.data();
    let triangles = face_triangles(mesh);
    let count = places.len();
    let mut position = vec![usize::MAX; data.faces.len()];
    for (index, face) in places.iter().enumerate() {
        position[*face] = index;
    }
    let folded = |face: usize| prepared.folded.contains(&data.faces[face].id);
    let normals: Vec<DVec3> = places
        .iter()
        .map(|face| {
            prepared.face_normals[*face]
                .as_dvec3()
                .normalize_or(DVec3::Y)
        })
        .collect();
    // Each face on its own plane, upright, across and up.
    let local: Vec<Vec<DVec2>> = places
        .iter()
        .zip(&normals)
        .map(|(face, normal)| {
            let (across, up) = upright(*normal);
            data.faces[*face]
                .corners
                .iter()
                .map(|corner| {
                    let at = mesh
                        .position(corner.vertex)
                        .expect("Validated vertex")
                        .as_dvec3();
                    DVec2::new(at.dot(across), at.dot(up))
                })
                .collect()
        })
        .collect();
    let within = angle.cos() - ANGLE_ROUNDING;
    let mut hinges: Vec<Vec<Hinge>> = vec![Vec::new(); count];
    // The seams each face shares with another of the faces: the neighbour, and where the edge
    // starts in each.
    let mut kept_apart: Vec<Vec<(usize, usize, usize)>> = vec![Vec::new(); count];
    let mut free_edges = 0;
    for (edge, uses) in prepared.incident_faces.iter().enumerate() {
        let &[(first, a), (second, b)] = uses.as_slice() else {
            continue;
        };
        let (i, j) = (position[first], position[second]);
        if i == usize::MAX || j == usize::MAX {
            continue;
        }
        if seams.contains(&edge) {
            kept_apart[i].push((j, a, b));
            kept_apart[j].push((i, b, a));
            continue;
        }
        free_edges += 1;
        let mirrored = data.faces[first].corners[a].vertex == data.faces[second].corners[b].vertex;
        if folded(first) || folded(second) || mirrored {
            continue;
        }
        let alike = normals[i].dot(normals[j]);
        if !(alike > SAME_PLANE || alike >= within) {
            continue;
        }
        let turn = 1. - alike;
        let turn = if turn > 0. { turn.to_bits() } else { 0 };
        hinges[i].push(Hinge {
            other: j,
            edge,
            here: a,
            there: b,
            turn,
        });
        hinges[j].push(Hinge {
            other: i,
            edge,
            here: b,
            there: a,
            turn,
        });
    }
    let shapes: Vec<&[Triangle]> = places.iter().map(|face| triangles[*face]).collect();
    let mut grid = Grid::new(&local);
    let mut island = vec![usize::MAX; count];
    let mut laid: Vec<Vec<DVec2>> = vec![Vec::new(); count];
    let mut refused = Refused::default();
    let mut groups = Vec::new();
    for seed in 0..count {
        if island[seed] != usize::MAX {
            continue;
        }
        let number = groups.len();
        grid.clear();
        island[seed] = number;
        laid[seed] = local[seed].clone();
        grid.insert(seed, &laid[seed]);
        let mut members = vec![seed];
        // The least turn first, then the earlier face, then the earlier edge.
        let mut ways = BinaryHeap::new();
        let open = |ways: &mut BinaryHeap<_>, from: usize, island: &[usize]| {
            for hinge in &hinges[from] {
                if island[hinge.other] == usize::MAX {
                    ways.push(Reverse((
                        hinge.turn,
                        hinge.other,
                        hinge.edge,
                        from,
                        hinge.there,
                        hinge.here,
                    )));
                }
            }
        };
        open(&mut ways, seed, &island);
        while let Some(Reverse((_, face, _, from, start, start_from))) = ways.pop() {
            if island[face] != usize::MAX {
                continue;
            }
            let Some(placed) = hinged(&laid[from], start_from, &local[face], start) else {
                refused.hinge += 1;
                continue;
            };
            let closes = kept_apart[face].iter().any(|&(other, here, there)| {
                island[other] == number
                    && same_line(
                        &placed,
                        here,
                        &laid[other],
                        there,
                        mirrored_at(data, places, face, here, other, there),
                    )
            });
            if closes {
                refused.seam += 1;
                continue;
            }
            if grid.overlaps(face, &placed, shapes[face], &laid, &shapes, &members) {
                refused.overlap += 1;
                continue;
            }
            island[face] = number;
            grid.insert(face, &placed);
            laid[face] = placed;
            members.push(face);
            open(&mut ways, face, &island);
        }
        members.sort_unstable();
        stand_up(&members, &mut laid, &local);
        groups.push(group(places, &members, &laid));
    }
    Unfolding {
        groups,
        free_edges,
        refused,
    }
}

/// Turns an island, `members` in the order of the piece laid at `laid`, so that its largest
/// face stands as it does on its own plane (`local`, upright as [`super::auto_layout`] lays a
/// face): its sides then run along the rows and columns of pixels as Auto UV would lay them.
/// Of faces as large as one another, within [`SAME_SIZE`], the earlier in the piece; when that
/// is the first face, which the island was laid from, nothing moves.
fn stand_up(members: &[usize], laid: &mut [Vec<DVec2>], local: &[Vec<DVec2>]) {
    let area = |corners: &[DVec2]| {
        let twice: f64 = (0..corners.len())
            .map(|i| corners[i].perp_dot(corners[(i + 1) % corners.len()]))
            .sum();
        twice.abs() * 0.5
    };
    let Some((&first, rest)) = members.split_first() else {
        return;
    };
    let mut largest = (first, area(&local[first]));
    for &member in rest {
        let size = area(&local[member]);
        if size > largest.1 * (1. + SAME_SIZE) {
            largest = (member, size);
        }
    }
    let face = largest.0;
    if face == first {
        return;
    }
    // The turn from the face as laid to the face as it stands, along its longest side.
    let corners = &local[face];
    let side = (0..corners.len())
        .max_by(|a, b| {
            let length = |i: usize| corners[i].distance(corners[(i + 1) % corners.len()]);
            length(*a).total_cmp(&length(*b)).then(b.cmp(a))
        })
        .expect("A face has corners");
    let next = (side + 1) % corners.len();
    let (from, to) = (
        laid[face][next] - laid[face][side],
        corners[next] - corners[side],
    );
    let scale = from.length() * to.length();
    if scale <= 0. {
        return;
    }
    let (cos, sin) = (from.dot(to) / scale, from.perp_dot(to) / scale);
    if sin.abs() <= SAME_SIZE && cos > 0. {
        return;
    }
    for member in members {
        for corner in &mut laid[*member] {
            *corner = DVec2::new(
                cos * corner.x - sin * corner.y,
                sin * corner.x + cos * corner.y,
            );
        }
    }
}

/// Whether the edge that starts at the corner `here` of `face` runs the same way in `other`,
/// where it starts at `there`: one of the two faces faces the other side.
fn mirrored_at(
    data: &crate::geometry::MeshData,
    places: &[usize],
    face: usize,
    here: usize,
    other: usize,
    there: usize,
) -> bool {
    data.faces[places[face]].corners[here].vertex == data.faces[places[other]].corners[there].vertex
}

/// The corners of a face at `local` (on its own plane) turned about the edge that starts at its
/// corner `start`, onto the island where a neighbour laid at `from` has the same edge starting
/// at its corner `start_from`, running the other way. The two ends of the edge take the very
/// points the neighbour has there. None when the edge is not as long on the two planes.
fn hinged(from: &[DVec2], start_from: usize, local: &[DVec2], start: usize) -> Option<Vec<DVec2>> {
    let end = (start + 1) % local.len();
    // The face runs along the edge the other way: from the end of it in the neighbour.
    let (first, last) = (from[(start_from + 1) % from.len()], from[start_from]);
    let (along, own) = (last - first, local[end] - local[start]);
    let (length, own_length) = (along.length(), own.length());
    if !(length > 0. && own_length > 0.)
        || (length - own_length).abs() > HINGE_TOLERANCE * length.max(own_length)
    {
        return None;
    }
    let (to, from_direction) = (along / length, own / own_length);
    let (cos, sin) = (from_direction.dot(to), from_direction.perp_dot(to));
    Some(
        local
            .iter()
            .enumerate()
            .map(|(corner, at)| {
                if corner == start {
                    first
                } else if corner == end {
                    last
                } else {
                    let v = *at - local[start];
                    first + DVec2::new(cos * v.x - sin * v.y, sin * v.x + cos * v.y)
                }
            })
            .collect(),
    )
}

/// Whether the edge that starts at the corner `here` of a face laid at `placed` is the same
/// line as in a face laid at `other`, where it starts at `there`: both ends within
/// [`HINGE_TOLERANCE`] of its length.
fn same_line(placed: &[DVec2], here: usize, other: &[DVec2], there: usize, mirrored: bool) -> bool {
    let (a, b) = (placed[here], placed[(here + 1) % placed.len()]);
    let (c, d) = (other[there], other[(there + 1) % other.len()]);
    // Faces usually run along their edge in opposite directions.
    let (c, d) = if mirrored { (c, d) } else { (d, c) };
    let tolerance = HINGE_TOLERANCE * a.distance(b);
    a.distance(c) <= tolerance && b.distance(d) <= tolerance
}

/// An island as a [`Group`]: the corners of its faces down the image from its top-left
/// corner, in units of the piece.
fn group(places: &[usize], members: &[usize], laid: &[Vec<DVec2>]) -> Group {
    // Up on the plane is up on the image, where rows go down.
    let mut faces: Vec<(usize, Vec<DVec2>)> = members
        .iter()
        .map(|member| {
            let corners = laid[*member]
                .iter()
                .map(|at| DVec2::new(at.x, -at.y))
                .collect();
            (places[*member], corners)
        })
        .collect();
    let (min, max) = faces
        .iter()
        .flat_map(|(_, corners)| corners)
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(min, max), at| {
            (min.min(*at), max.max(*at))
        });
    for at in faces.iter_mut().flat_map(|(_, corners)| corners) {
        *at -= min;
    }
    Group {
        faces,
        extent: max - min,
    }
}

/// The faces of one island in the cells of a square grid, to find quickly those a new face
/// might lie on.
struct Grid {
    /// The side of a cell: the middle size of the faces.
    cell: f64,
    cells: HashMap<(i64, i64), Vec<usize>>,
    /// Faces too large for the grid, checked against every new face.
    large: Vec<usize>,
    /// The last try each face was looked at in, so a face in several cells counts once.
    seen: Vec<usize>,
    tries: usize,
}

impl Grid {
    fn new(local: &[Vec<DVec2>]) -> Self {
        let mut sizes: Vec<f64> = local
            .iter()
            .map(|corners| {
                let (min, max) = bounds(corners);
                (max - min).max_element()
            })
            .collect();
        sizes.sort_by(f64::total_cmp);
        let middle = sizes.get(sizes.len() / 2).copied().unwrap_or(1.);
        Self {
            cell: if middle > 0. && middle.is_finite() {
                middle
            } else {
                1.
            },
            cells: HashMap::new(),
            large: Vec::new(),
            seen: vec![usize::MAX; local.len()],
            tries: 0,
        }
    }

    fn clear(&mut self) {
        self.cells.clear();
        self.large.clear();
    }

    /// The cells a box covers, or none when they are more than [`CELLS_PER_FACE`].
    fn span(&self, (min, max): (DVec2, DVec2)) -> Option<[i64; 4]> {
        let low = (min / self.cell).floor();
        let high = (max / self.cell).floor();
        let (wide, tall) = (high.x - low.x + 1., high.y - low.y + 1.);
        (wide * tall <= CELLS_PER_FACE as f64).then_some([
            low.x as i64,
            low.y as i64,
            high.x as i64,
            high.y as i64,
        ])
    }

    fn insert(&mut self, face: usize, corners: &[DVec2]) {
        match self.span(bounds(corners)) {
            Some([left, top, right, bottom]) => {
                for x in left..=right {
                    for y in top..=bottom {
                        self.cells.entry((x, y)).or_default().push(face);
                    }
                }
            }
            None => self.large.push(face),
        }
    }

    /// Whether `face`, laid at `corners`, lies on a face of the island: `members`, laid at
    /// `laid`, each with its triangles in `shapes`.
    fn overlaps(
        &mut self,
        face: usize,
        corners: &[DVec2],
        triangles: &[Triangle],
        laid: &[Vec<DVec2>],
        shapes: &[&[Triangle]],
        members: &[usize],
    ) -> bool {
        self.tries += 1;
        let tries = self.tries;
        let span = self.span(bounds(corners));
        let own: Vec<[DVec2; 3]> = triangles
            .iter()
            .map(|triangle| triangle.corners.map(|corner| corners[corner]))
            .collect();
        let check = |other: usize, seen: &mut [usize]| {
            if other == face || seen[other] == tries {
                return false;
            }
            seen[other] = tries;
            shapes[other].iter().any(|triangle| {
                let theirs = triangle.corners.map(|corner| laid[other][corner]);
                own.iter().any(|mine| cross(mine, &theirs))
            })
        };
        let Self {
            cells, large, seen, ..
        } = self;
        if large.iter().any(|other| check(*other, seen)) {
            return true;
        }
        match span {
            Some([left, top, right, bottom]) => (left..=right).any(|x| {
                (top..=bottom).any(|y| {
                    cells
                        .get(&(x, y))
                        .is_some_and(|faces| faces.iter().any(|other| check(*other, seen)))
                })
            }),
            None => members.iter().any(|other| check(*other, seen)),
        }
    }
}

/// The smallest box around `corners`.
fn bounds(corners: &[DVec2]) -> (DVec2, DVec2) {
    corners
        .iter()
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(min, max), at| {
            (min.min(*at), max.max(*at))
        })
}

/// Whether two triangles lie on one another: no side of either has the other wholly on its
/// outer side, or deeper into it than [`TOUCH`] of their size. A triangle without area for its
/// own size (a line) lies on nothing; a small triangle on a large one still lies on it.
fn cross(a: &[DVec2; 3], b: &[DVec2; 3]) -> bool {
    let (a_min, a_max) = bounds(a);
    let (b_min, b_max) = bounds(b);
    let (a_size, b_size) = ((a_max - a_min).max_element(), (b_max - b_min).max_element());
    let slack = TOUCH * a_size.max(b_size);
    if a_min.x >= b_max.x - slack
        || b_min.x >= a_max.x - slack
        || a_min.y >= b_max.y - slack
        || b_min.y >= a_max.y - slack
    {
        return false;
    }
    // Twice the area, against the square of the triangle's own size: measured against the
    // other's, a face a thousand times smaller would count as a line and could lie on it.
    let area = |t: &[DVec2; 3]| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs();
    if area(a) <= TOUCH * a_size * a_size || area(b) <= TOUCH * b_size * b_size {
        return false;
    }
    let span = |t: &[DVec2; 3], axis: DVec2| {
        t.iter()
            .map(|at| at.dot(axis))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
                (low.min(value), high.max(value))
            })
    };
    for t in [a, b] {
        for side in 0..3 {
            let along = t[(side + 1) % 3] - t[side];
            let length = along.length();
            if length == 0. {
                continue;
            }
            let axis = along.perp() / length;
            let ((a_low, a_high), (b_low, b_high)) = (span(a, axis), span(b, axis));
            if a_high <= b_low + slack || b_high <= a_low + slack {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Corner, MeshData};

    /// A piece of the faces `faces`, each a list of places in `points`.
    fn piece(points: &[[f32; 3]], faces: &[&[usize]]) -> EditableMesh {
        let mut data = MeshData::default();
        let ids: Vec<u32> = points
            .iter()
            .map(|at| data.add_vertex((*at).into()).unwrap())
            .collect();
        for face in faces {
            data.add_face(
                face.iter()
                    .map(|at| Corner {
                        vertex: ids[*at],
                        uv: [0., 0.],
                        normal: None,
                    })
                    .collect(),
            )
            .unwrap();
        }
        data.complete_edges().unwrap();
        EditableMesh::new(data).unwrap()
    }

    #[test]
    fn triangles_that_share_a_side_or_a_corner_do_not_lie_on_one_another() {
        let t = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| [a.into(), b.into(), c.into()];
        let one = t([0., 0.], [1., 0.], [0., 1.]);
        // The other side of the diagonal, a corner shared, and apart.
        assert!(!cross(&one, &t([1., 0.], [1., 1.], [0., 1.])));
        assert!(!cross(&one, &t([1., 0.], [2., 0.], [2., 1.])));
        assert!(!cross(&one, &t([3., 3.], [4., 3.], [3., 4.])));
        // Into it, by a little or wholly; one inside the other.
        assert!(cross(&one, &t([0.4, 0.4], [2., 0.], [2., 2.])));
        assert!(cross(&one, &t([-1., -1.], [3., -1.], [-1., 3.])));
        assert!(cross(&t([0.1, 0.1], [0.3, 0.1], [0.1, 0.3]), &one));
        // A line has no area to lie on anything.
        assert!(!cross(&one, &t([0., 0.], [1., 1.], [2., 2.])));
        // A face a thousand times smaller still lies on a large one, either way round, and
        // still only touches it along a side they share.
        let large = t([0., 0.], [2000., 0.], [0., 2000.]);
        let small = t([10., 10.], [11., 10.], [10., 11.]);
        assert!(cross(&small, &large));
        assert!(cross(&large, &small));
        assert!(!cross(&t([10., 0.], [11., 0.], [10., -1.]), &large));
        assert!(!cross(&large, &t([10., 0.], [11., 0.], [10.5, -1.])));
        // A sliver along the large face's side is a line for its own size, as before.
        assert!(!cross(&t([10., 10.], [11., 10.], [12., 10.]), &large));
    }

    #[test]
    fn faces_far_larger_than_the_rest_are_checked_outside_the_grid() {
        // Eight unit triangles and one square 64 units a side: the cell is the middle size, 1,
        // so the square covers 65 × 65 cells, more than CELLS_PER_FACE.
        let unit = |x: f64, y: f64| {
            vec![
                DVec2::new(x, y),
                DVec2::new(x + 1., y),
                DVec2::new(x, y + 1.),
            ]
        };
        let square: Vec<DVec2> = [[0., 0.], [64., 0.], [64., 64.], [0., 64.]]
            .into_iter()
            .map(DVec2::from)
            .collect();
        let mut local: Vec<Vec<DVec2>> = (0..8).map(|_| unit(0., 0.)).collect();
        local.push(square.clone());
        let triangle = |corners| Triangle { face: 0, corners };
        let three = [triangle([0, 1, 2])];
        let two = [triangle([0, 1, 2]), triangle([0, 2, 3])];
        let shapes: Vec<&[Triangle]> = (0..9)
            .map(|face| if face == 8 { &two[..] } else { &three[..] })
            .collect();
        let mut laid: Vec<Vec<DVec2>> = (0..8).map(|at| unit(20. + 3. * at as f64, 20.)).collect();
        laid.push(square.clone());
        let mut grid = Grid::new(&local);
        assert_eq!(grid.span(bounds(&square)), None);
        assert!(grid.span(bounds(&laid[0])).is_some());

        // The square in the island: a small face laid inside it is found in the large list, and
        // one laid outside is not.
        grid.insert(8, &square);
        assert_eq!(grid.large, [8]);
        assert!(grid.cells.is_empty());
        let inside = unit(10., 10.);
        let outside = unit(100., 100.);
        assert!(grid.overlaps(0, &inside, &three, &laid, &shapes, &[8]));
        assert!(!grid.overlaps(0, &outside, &three, &laid, &shapes, &[8]));
        // A new island forgets it.
        grid.clear();
        assert!(!grid.overlaps(0, &inside, &three, &laid, &shapes, &[]));

        // Small faces in the island: the square laid over them is checked against the members,
        // since it covers too many cells to look them up.
        for (face, corners) in laid.iter().enumerate().take(4) {
            grid.insert(face, corners);
        }
        assert!(grid.overlaps(8, &square, &two, &laid, &shapes, &[0, 1, 2, 3]));
        assert!(!grid.overlaps(8, &square, &two, &laid, &shapes, &[]));
        let away: Vec<DVec2> = square.iter().map(|at| *at + DVec2::new(200., 0.)).collect();
        assert!(!grid.overlaps(8, &away, &two, &laid, &shapes, &[0, 1, 2, 3]));
    }

    #[test]
    fn a_fan_that_would_wrap_onto_itself_is_split_by_the_overlap_test() {
        // Twelve triangles around a point, their outer corners up and down by turns: more than
        // a full turn around it, so unfolded whole the last would lie on the first.
        let mut points = vec![[0., 0., 0.]];
        for step in 0..12 {
            let turn = step as f32 * std::f32::consts::TAU / 12.;
            let height = if step % 2 == 0 { 0.6 } else { -0.6 };
            points.push([turn.cos(), height, turn.sin()]);
        }
        let faces: Vec<Vec<usize>> = (0..12)
            .map(|step| vec![0, 1 + (step + 1) % 12, 1 + step])
            .collect();
        let faces: Vec<&[usize]> = faces.iter().map(Vec::as_slice).collect();
        let fan = piece(&points, &faces);
        let places: Vec<usize> = (0..12).collect();
        let unfolded = unfold(&fan, &places, std::f64::consts::PI, &HashSet::new());
        assert!(unfolded.refused.overlap > 0);
        assert_eq!(unfolded.refused.hinge, 0);
        assert!(unfolded.groups.len() >= 2, "{}", unfolded.groups.len());
        assert_eq!(unfolded.free_edges, 12);
    }
}
