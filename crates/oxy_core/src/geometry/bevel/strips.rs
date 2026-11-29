//! The construction of a bevel by strips, from the analysis at one width: the new points, the
//! strips along each rounded edge, the faces that close the steps and the old faces redone
//! around the ends. Nothing is written into the mesh here: [`assemble`] does that once the
//! checks passed, so a width that fails costs no copy of the piece.
//!
//! The order is fixed (desenho.md 4.1): points edge by edge in the order of the selection, the
//! end at its first vertex and then the one at its second, each from face A to face B, then the
//! crossings with the flat edges, end by end; faces, all strips first and then the faces that
//! close the steps and the floors. Nothing here walks a hash map.
use super::{
    super::{ComponentId as Id, Corner, EditableMesh, MAX_FACE_CORNERS, MeshData},
    CORNERS, Failure, Refusal,
    ends::{Analysis, End, Kind, Limit, LimitKind, Plan},
    fan::point,
    sectors::{self, Mark, Onto},
};
use glam::{DVec3, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet};

/// A corner of a face the strips make or redo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum At {
    /// A vertex of the piece.
    Old(Id),
    /// An index into [`Built::points`].
    New(usize),
}

/// A corner, with what it shows.
#[derive(Clone, Debug)]
pub(super) struct Spot {
    pub at: At,
    pub uv: [f32; 2],
    pub normal: Option<[f32; 3]>,
}

/// A face the strips make.
#[derive(Clone, Debug)]
pub(super) struct Made {
    pub spots: Vec<Spot>,
    /// The selected edge whose rounding makes it.
    pub owner: Id,
    /// The way its normal goes: out of the piece.
    pub facing: DVec3,
}

/// The bevel at one width, before it is written.
#[derive(Clone, Debug)]
pub(super) struct Built {
    /// The new points, in the order they are made: where, the selected edge whose rounding makes
    /// each one (the first of the two at a join) and the end it belongs to (its index in the
    /// plan's ends).
    pub points: Vec<(DVec3, Id, usize)>,
    /// How many of `points` are points of the sections; the crossings come after them.
    pub sections: usize,
    /// Old faces with new corners, by index into the faces of the mesh, in the order of the mesh.
    pub redone: Vec<(usize, Vec<Spot>)>,
    /// The strips, then the faces that close the steps.
    pub made: Vec<Made>,
}

impl Built {
    pub(super) fn position(&self, mesh: &EditableMesh, at: At) -> DVec3 {
        match at {
            At::Old(id) => point(mesh, id),
            At::New(i) => self.points[i].0,
        }
    }
    /// The selected edge whose rounding makes the first new corner of `spots`.
    pub(super) fn owner(&self, spots: &[Spot]) -> Option<Id> {
        spots.iter().find_map(|s| match s.at {
            At::New(i) => Some(self.points[i].1),
            At::Old(_) => None,
        })
    }
}

/// What takes the place of one corner of an old face at an end.
#[derive(Clone, Copy, Debug)]
enum Piece {
    /// The corner stays.
    Kept,
    /// A new point on the side from the corner to `toward`, `t` of the way along it.
    Side { point: usize, toward: Id, t: f64 },
    /// A new point inside the face.
    Inside { point: usize },
}

/// The other end of the edge at `index` from `vertex`.
fn across(mesh: &EditableMesh, index: usize, vertex: Id) -> Id {
    let ends = mesh.data().edges[index].vertices;
    if ends[0] == vertex { ends[1] } else { ends[0] }
}

/// Whether `face` runs the edge at `index` from `from`.
fn runs_from(mesh: &EditableMesh, index: usize, face: usize, from: Id) -> bool {
    mesh.prepared().incident_faces[index]
        .iter()
        .find(|(f, _)| *f == face)
        .is_some_and(|&(_, corner)| mesh.data().faces[face].corners[corner].vertex == from)
}

/// A side of a new face, by its two points, either way round.
fn key(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// `ring` with the crossings that lie on its sides, in order along each.
fn with_crossings(
    ring: Vec<At>,
    points: &[(DVec3, Id, usize)],
    on: &BTreeMap<(usize, usize), Vec<usize>>,
) -> Vec<At> {
    let count = ring.len();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(ring[i]);
        if let (At::New(a), At::New(b)) = (ring[i], ring[(i + 1) % count])
            && let Some(list) = on.get(&key(a, b))
        {
            let mut list = list.clone();
            let from = points[a].0;
            list.sort_by(|&x, &y| {
                from.distance(points[x].0)
                    .total_cmp(&from.distance(points[y].0))
            });
            out.extend(list.into_iter().map(At::New));
        }
    }
    out
}

/// The corners of a new face, with the provisional UVs of the clip's caps (the atlas maps them
/// afterwards).
fn provisional(points: impl IntoIterator<Item = At>) -> Vec<Spot> {
    let points: Vec<At> = points.into_iter().collect();
    let count = points.len();
    points
        .into_iter()
        .enumerate()
        .map(|(i, at)| Spot {
            at,
            uv: [i as f32 / count as f32, 0.],
            normal: None,
        })
        .collect()
}

/// Builds the bevel that `plan` describes. `plan` has no limits: every vertex of the selection
/// has its end.
pub(super) fn build(
    mesh: &EditableMesh,
    analysis: &Analysis,
    plan: &Plan,
) -> Result<Built, Failure> {
    let s = analysis.segments as usize;
    let width = plan.width;
    let frames = &analysis.frames;
    let ends: BTreeMap<Id, (usize, &End)> = plan
        .ends
        .iter()
        .enumerate()
        .map(|(n, e)| (e.vertex, (n, e)))
        .collect();
    // The points of each end of each frame, at unit width carried to the width; a join makes
    // them once, with the first edge, and the second takes them.
    let mut points: Vec<(DVec3, Id, usize)> = Vec::new();
    let mut made_at = BTreeMap::<(Id, usize), Vec<usize>>::new();
    for (i, frame) in frames.iter().enumerate() {
        for vertex in frame.ends {
            let (n, end) = ends[&vertex];
            let ids = if end.frames[0] == i {
                end.sections[0]
                    .iter()
                    .map(|&c| {
                        points.push((end.position + c * width, frame.id, n));
                        points.len() - 1
                    })
                    .collect()
            } else {
                let first = &made_at[&(vertex, end.frames[0])];
                end.welds.iter().map(|&j| first[j]).collect()
            };
            made_at.insert((vertex, i), ids);
        }
    }
    // The crossings with the flat edges, end by end, each also on a side of a strip.
    let sections = points.len();
    let mut crossed = BTreeMap::<(usize, usize), usize>::new();
    let mut on_sides = BTreeMap::<(usize, usize), Vec<usize>>::new();
    for (n, end) in plan.ends.iter().enumerate() {
        for (c, crossing) in end.crossings.iter().enumerate() {
            let (frame, a, b) = match crossing.onto {
                Onto::Along { frame, k } => {
                    let other = frames[frame].across(end.vertex);
                    (
                        frame,
                        made_at[&(end.vertex, frame)][k],
                        made_at[&(other, frame)][k],
                    )
                }
                Onto::Across { frame, k } => {
                    let ids = &made_at[&(end.vertex, frame)];
                    (frame, ids[k], ids[k + 1])
                }
            };
            points.push((end.position + crossing.at * width, frames[frame].id, n));
            crossed.insert((n, c), points.len() - 1);
            on_sides
                .entry(key(a, b))
                .or_default()
                .push(points.len() - 1);
        }
    }
    // What each end puts in place of its vertex in the faces around it, and the points that
    // slide onto a side whose end stays (a step's or a floor's).
    let mut pieces = BTreeMap::<(usize, Id), Vec<Piece>>::new();
    let mut inserted = BTreeMap::<(Id, Id), Vec<(f64, usize)>>::new();
    let mut touched = BTreeSet::<usize>::new();
    for (n, end) in plan.ends.iter().enumerate() {
        let vertex = end.vertex;
        let ids = &made_at[&(vertex, end.frames[0])];
        let id = |p: sectors::Point| match p {
            sectors::Point::Section(k) => ids[k],
            sectors::Point::Crossing(c) => crossed[&(n, c)],
        };
        let along = |edge: usize, length: f64| {
            let toward = across(mesh, edge, vertex);
            (
                toward,
                length * width / point(mesh, toward).distance(end.position),
            )
        };
        for (face, marks) in &end.faces {
            let list = marks
                .iter()
                .map(|mark| match *mark {
                    Mark::Kept => Piece::Kept,
                    Mark::Point {
                        point,
                        on: Some((edge, length)),
                    } => {
                        let (toward, t) = along(edge, length);
                        Piece::Side {
                            point: id(point),
                            toward,
                            t,
                        }
                    }
                    Mark::Point { point, on: None } => Piece::Inside { point: id(point) },
                })
                .collect();
            let previous = pieces.insert((*face, vertex), list);
            debug_assert!(previous.is_none(), "one end for each corner");
        }
        for insert in &end.inserted {
            // The faces across the side that keep the vertex take the point.
            let (toward, t) = along(insert.edge, insert.length);
            inserted
                .entry((vertex, toward))
                .or_default()
                .push((t, id(insert.point)));
            touched.extend(
                mesh.prepared().incident_faces[insert.edge]
                    .iter()
                    .map(|&(f, _)| f),
            );
        }
    }
    touched.extend(pieces.keys().map(|&(face, _)| face));
    for list in inserted.values_mut() {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let mut built = Built {
        points,
        sections,
        redone: Vec::new(),
        made: Vec::new(),
    };
    for &face in &touched {
        let spots = redo(mesh, &built, face, &pieces, &inserted);
        let owner = || built.owner(&spots).unwrap_or(frames[0].id);
        if spots.len() < 3 {
            // The width has passed what the face had room for.
            return Err(Failure::Limits(vec![Limit {
                kind: LimitKind::Overlap,
                component: owner(),
                reached: None,
                others: Vec::new(),
                fits: None,
            }]));
        }
        if spots.len() > MAX_FACE_CORNERS {
            let mut refusal = Refusal::from(CORNERS);
            refusal.component = Some(owner());
            return Err(Failure::Refused(refusal));
        }
        built.redone.push((face, spots));
    }
    // The strips, edge by edge and from face A to face B.
    for (i, frame) in frames.iter().enumerate() {
        let (first, second) = (&made_at[&(frame.ends[0], i)], &made_at[&(frame.ends[1], i)]);
        let forward = runs_from(mesh, frame.edge, frame.faces[0], frame.ends[0]);
        let facing = frame.normals[0] + frame.normals[1];
        for k in 0..s {
            let quad = if forward {
                [first[k], first[k + 1], second[k + 1], second[k]]
            } else {
                [first[k], second[k], second[k + 1], first[k + 1]]
            };
            let ring = with_crossings(quad.map(At::New).to_vec(), &built.points, &on_sides);
            built.made.push(Made {
                spots: provisional(ring),
                owner: frame.id,
                facing,
            });
        }
    }
    // The faces that close the steps and the floors, in the order the ends first appear: a
    // step's runs its arc against the strips and faces away from the rounded edge, a floor's
    // lies on the floor and faces as it does.
    for end in plan.ends.iter().filter(|e| e.keeps_vertex()) {
        let i = end.frames[0];
        let frame = &frames[i];
        let ids = &made_at[&(end.vertex, i)];
        let mut ring: Vec<At> = ids.iter().map(|&p| At::New(p)).collect();
        let facing = if end.kind == Kind::Floor {
            let around = |ring: &[At]| {
                let origin = end.position;
                let corners: Vec<DVec3> = std::iter::once(origin)
                    .chain(ring.iter().map(|&at| built.position(mesh, at)))
                    .map(|p| p - origin)
                    .collect();
                let count = corners.len();
                (0..count)
                    .map(|k| corners[k].cross(corners[(k + 1) % count]))
                    .sum::<DVec3>()
            };
            if around(&ring).dot(end.normal) < 0. {
                ring.reverse();
            }
            end.normal
        } else {
            let forward = runs_from(mesh, frame.edge, frame.faces[0], frame.ends[0]);
            if forward != (end.vertex == frame.ends[1]) {
                ring.reverse();
            }
            if end.vertex == frame.ends[0] {
                frame.direction
            } else {
                -frame.direction
            }
        };
        ring.insert(0, At::Old(end.vertex));
        let ring = with_crossings(ring, &built.points, &on_sides);
        built.made.push(Made {
            spots: provisional(ring),
            owner: frame.id,
            facing,
        });
    }
    Ok(built)
}

/// The corners of `face` with the ends in place.
fn redo(
    mesh: &EditableMesh,
    built: &Built,
    face: usize,
    pieces: &BTreeMap<(usize, Id), Vec<Piece>>,
    inserted: &BTreeMap<(Id, Id), Vec<(f64, usize)>>,
) -> Vec<Spot> {
    let corners = &mesh.data().faces[face].corners;
    let count = corners.len();
    let kept = [Piece::Kept];
    let of = |i: usize| -> &[Piece] {
        pieces
            .get(&(face, corners[i % count].vertex))
            .map_or(&kept[..], Vec::as_slice)
    };
    let mut out: Vec<Spot> = Vec::with_capacity(count);
    let mut push = |spot: Spot| {
        if out.last().is_none_or(|last: &Spot| last.at != spot.at) {
            out.push(spot);
        }
    };
    for i in 0..count {
        let (corner, next) = (&corners[i], &corners[(i + 1) % count]);
        let here = of(i);
        for piece in here {
            push(match *piece {
                Piece::Kept => Spot {
                    at: At::Old(corner.vertex),
                    uv: corner.uv,
                    normal: corner.normal,
                },
                Piece::Side { point, toward, t } => {
                    let other = if next.vertex == toward {
                        next
                    } else {
                        &corners[(i + count - 1) % count]
                    };
                    debug_assert_eq!(other.vertex, toward);
                    lerp(corner, other, t, At::New(point))
                }
                Piece::Inside { point } => inside(mesh, face, built.points[point].0, point),
            });
        }
        // Points slid onto this side from an end that stays, in order along it.
        if matches!(here.last(), Some(Piece::Kept))
            && let Some(list) = inserted.get(&(corner.vertex, next.vertex))
        {
            for &(t, point) in list {
                push(lerp(corner, next, t, At::New(point)));
            }
        }
        if matches!(of(i + 1).first(), Some(Piece::Kept))
            && let Some(list) = inserted.get(&(next.vertex, corner.vertex))
        {
            for &(t, point) in list.iter().rev() {
                push(lerp(corner, next, 1. - t, At::New(point)));
            }
        }
    }
    while out.len() > 1 && out.first().map(|s| s.at) == out.last().map(|s| s.at) {
        out.pop();
    }
    out
}

/// The corner `t` of the way from `a` to `b`, as the clip makes one.
fn lerp(a: &Corner, b: &Corner, t: f64, at: At) -> Spot {
    let t = t as f32;
    Spot {
        at,
        uv: Vec2::from(a.uv).lerp(Vec2::from(b.uv), t).to_array(),
        normal: a.normal.zip(b.normal).map(|(a, b)| {
            Vec3::from(a)
                .lerp(Vec3::from(b), t)
                .normalize_or_zero()
                .to_array()
        }),
    }
}

/// A new corner inside `face` at `p`: its UV and normal from the triangle of the face that
/// holds it (or comes nearest), by barycentric weights, exact for an affine mapping.
fn inside(mesh: &EditableMesh, face: usize, p: DVec3, point_index: usize) -> Spot {
    let prepared = mesh.prepared();
    let corners = &mesh.data().faces[face].corners;
    let first = prepared
        .triangles
        .partition_point(|t| prepared.faces[&t.face] < face);
    let id = mesh.data().faces[face].id;
    let weights = |t: [usize; 3]| -> [f64; 3] {
        let [a, b, c] = t.map(|i| point(mesh, corners[i].vertex));
        let (u, v) = (b - a, c - a);
        let normal = u.cross(v);
        let area = normal.length_squared();
        if area <= 0. {
            return [f64::NEG_INFINITY; 3];
        }
        let q = p - a;
        let wb = normal.dot(q.cross(v)) / area;
        let wc = normal.dot(u.cross(q)) / area;
        [1. - wb - wc, wb, wc]
    };
    let best = prepared.triangles[first..]
        .iter()
        .take_while(|t| t.face == id)
        .map(|t| (t.corners, weights(t.corners)))
        .max_by(|a, b| {
            let least = |w: &[f64; 3]| w[0].min(w[1]).min(w[2]);
            least(&a.1).total_cmp(&least(&b.1))
        });
    let Some((triangle, w)) = best.filter(|(_, w)| w[0].is_finite()) else {
        let corner = &corners[0];
        return Spot {
            at: At::New(point_index),
            uv: corner.uv,
            normal: None,
        };
    };
    let pick = triangle.map(|i| &corners[i]);
    let uv = (0..3).fold(DVec3::ZERO, |sum, k| {
        sum + DVec3::new(f64::from(pick[k].uv[0]), f64::from(pick[k].uv[1]), 0.) * w[k]
    });
    let normal = match (pick[0].normal, pick[1].normal, pick[2].normal) {
        (Some(a), Some(b), Some(c)) => Some(
            (Vec3::from(a).as_dvec3() * w[0]
                + Vec3::from(b).as_dvec3() * w[1]
                + Vec3::from(c).as_dvec3() * w[2])
                .as_vec3()
                .normalize_or_zero()
                .to_array(),
        ),
        _ => None,
    };
    Spot {
        at: At::New(point_index),
        uv: [uv.x as f32, uv.y as f32],
        normal,
    }
}

/// Writes `built` into a copy of the piece: the new vertices and faces with fresh ids, in their
/// order, and each redone face in its place with its id. Answers the data and, for each face
/// the strips made or redid, the selected edge whose rounding did it.
pub(super) fn assemble(
    mesh: &EditableMesh,
    built: &Built,
) -> Result<(MeshData, BTreeMap<Id, Id>), String> {
    let mut data = mesh.data().clone();
    let ids = built
        .points
        .iter()
        .map(|(p, _, _)| data.add_vertex(p.as_vec3()))
        .collect::<Result<Vec<_>, _>>()?;
    let corners = |spots: &[Spot]| -> Vec<Corner> {
        spots
            .iter()
            .map(|s| Corner {
                vertex: match s.at {
                    At::Old(id) => id,
                    At::New(i) => ids[i],
                },
                uv: s.uv,
                normal: s.normal,
            })
            .collect()
    };
    let mut owners = BTreeMap::new();
    for (face, spots) in &built.redone {
        data.faces[*face].corners = corners(spots);
        if let Some(owner) = built.owner(spots) {
            owners.insert(data.faces[*face].id, owner);
        }
    }
    for made in &built.made {
        let id = data.add_face(corners(&made.spots))?;
        owners.insert(id, made.owner);
    }
    Ok((data, owners))
}
