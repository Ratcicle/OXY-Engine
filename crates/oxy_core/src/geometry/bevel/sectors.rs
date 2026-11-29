//! How the faces around an end take the new border, sector by sector. A sector, a run of
//! coplanar faces around the vertex, counts as one face for the strips; the flat edges inside it
//! (passive edges) are cut where the border passes, with a new point on each that the side of
//! the strip or of the arc there takes too (mapas/estudio/arredondar/desenho-reescrita.md 5.8).
//! A passive edge the border passes through a point of the section at ends there, and one in a
//! part of the sector the end keeps does not change.
//!
//! Everything is at unit width, from the vertex, as in `ends`.
use super::{
    super::{ComponentId as Id, EditableMesh},
    ends::{End, Frame, Kind},
    fan::{self, Fan, point},
};
use glam::DVec3;
use std::f64::consts::TAU;

/// What takes the place of the vertex in one face, in the order of the face.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Mark {
    /// The vertex stays.
    Kept,
    /// A new point, on the side of the face along an edge (the edge, and how far from the
    /// vertex at unit width) or inside the face.
    Point {
        point: Point,
        on: Option<(usize, f64)>,
    },
}

/// A new point of an end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Point {
    /// The point of the end's section with this index, counted along its first frame.
    Section(usize),
    /// The crossing with this index among the end's.
    Crossing(usize),
}

/// A side of a strip, by its frame and the points of its section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Onto {
    /// The long side of the strip of `frame` from its point `k` at this end (counted along that
    /// frame) to the same point at its other end.
    Along { frame: usize, k: usize },
    /// The side of the strips at this end between the points `k` and `k + 1` of the section of
    /// `frame`, the end's only frame.
    Across { frame: usize, k: usize },
}

/// Where the border crosses a passive edge: a new point.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Crossing {
    /// From the vertex, at unit width.
    pub at: DVec3,
    pub edge: usize,
    /// The side of the strip the point lies on, which takes it too.
    pub onto: Onto,
}

/// A point that slides onto an edge whose end stays: the faces on that side that keep the vertex
/// take it too.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Insert {
    pub edge: usize,
    pub point: Point,
    /// How far along the edge, at unit width.
    pub length: f64,
}

/// A point of a border.
#[derive(Clone, Copy, Debug)]
enum Node {
    /// A point of the section, `at` from the vertex, on an edge of the sector (`on`) or inside.
    Point {
        point: usize,
        at: DVec3,
        on: Option<(usize, f64)>,
    },
    /// The vertex stays: past this, the border runs along the edges of the sector it had.
    Vertex,
}

/// A line along a strip's long side, with its direction away from the node it starts at.
#[derive(Clone, Copy, Debug)]
struct Ray {
    onto: Onto,
    direction: DVec3,
}

/// The new border through one sector, in the order of the fan.
#[derive(Clone, Debug)]
struct Border {
    nodes: Vec<Node>,
    /// The long side of a strip that comes in before the first node, from its other end.
    lead: Option<Ray>,
    /// The one that goes on after the last node.
    trail: Option<Ray>,
    /// Between each node and the next, the side of the strips they run along; none toward the
    /// vertex.
    sides: Vec<Option<Onto>>,
}

impl Border {
    /// The border through the sector of a face beside a rounded edge: the long side of the
    /// strip on that face, then the leg; past a leg inside the face (a step's perpendicular),
    /// the vertex.
    fn beside(fan: &Fan, spoke: usize, frame: &Frame, along: Onto, leg: Node, vertex: Id) -> Self {
        let kept = matches!(leg, Node::Point { on: None, .. });
        let mut nodes = vec![leg];
        let mut sides = Vec::new();
        if kept {
            nodes.push(Node::Vertex);
            sides.push(None);
        }
        let ray = Some(Ray {
            onto: along,
            direction: frame.leaving(vertex),
        });
        if fan.spokes[spoke].edge == frame.edge {
            // The rounded edge starts the sector: the strip comes first.
            Self {
                nodes,
                lead: ray,
                trail: None,
                sides,
            }
        } else {
            nodes.reverse();
            Self {
                nodes,
                lead: None,
                trail: ray,
                sides,
            }
        }
    }
}

/// Fills in `end` what each face around it puts in place of the vertex, the points that slide
/// onto an edge whose end stays, and the crossings with the passive edges. `fan` is merged,
/// `segments` the bevel's, and `turn` how close, in radians, the direction of a passive edge
/// must come to a point of the section to pass through it.
pub(super) fn place(
    mesh: &EditableMesh,
    fan: &Fan,
    frames: &[Frame],
    end: &mut End,
    segments: u32,
    turn: f64,
) {
    let s = segments as usize;
    let sector = |face: usize| fan.of_face(face).expect("a face of the fan");
    let node = |leg: usize, end: &End| {
        let leg = &end.legs[leg];
        Node::Point {
            point: leg.point,
            at: leg.at,
            on: leg.on,
        }
    };
    let mut borders: Vec<(usize, Border)> = Vec::new();
    if let Kind::Join { .. } = end.kind {
        let pair = [end.frames[0], end.frames[1]];
        let [first, second] = pair.map(|f| &frames[f]);
        // The cap: the sector each of the two has a face in.
        let (x, y) = (0..2)
            .flat_map(|x| (0..2).map(move |y| (x, y)))
            .find(|&(x, y)| sector(first.faces[x]) == sector(second.faces[y]))
            .expect("a cap");
        let cap = sector(first.faces[x]);
        let caps = [first.faces[x], second.faces[y]];
        let rays = [0, 1].map(|i| {
            let frame = &frames[pair[i]];
            Ray {
                onto: Onto::Along {
                    frame: pair[i],
                    k: frame.counted_from(caps[i], 0),
                },
                direction: frame.leaving(end.vertex),
            }
        });
        let leads = usize::from(fan.spokes[cap].edge != first.edge);
        borders.push((
            cap,
            Border {
                nodes: vec![node(0, end)],
                lead: Some(rays[leads]),
                trail: Some(rays[1 - leads]),
                sides: Vec::new(),
            },
        ));
        for (i, wall) in [first.faces[1 - x], second.faces[1 - y]]
            .into_iter()
            .enumerate()
        {
            let frame = &frames[pair[i]];
            let along = Onto::Along {
                frame: pair[i],
                k: frame.counted_from(wall, 0),
            };
            let spoke = sector(wall);
            let border = Border::beside(fan, spoke, frame, along, node(1 + i, end), end.vertex);
            borders.push((spoke, border));
        }
    } else {
        let index = end.frames[0];
        let frame = &frames[index];
        for x in 0..2 {
            let k = if x == 0 { 0 } else { s };
            let along = Onto::Along { frame: index, k };
            let spoke = sector(frame.faces[x]);
            let border = Border::beside(fan, spoke, frame, along, node(x, end), end.vertex);
            borders.push((spoke, border));
            // The face across a leg that slides keeps the vertex where the end does.
            if end.keeps_vertex()
                && let Some((edge, length)) = end.legs[x].on
            {
                end.inserted.push(Insert {
                    edge,
                    point: Point::Section(end.legs[x].point),
                    length,
                });
            }
        }
        if end.kind == Kind::Slide {
            // The arc, from the leg on face A to the one on face B, as the sector beyond runs
            // around the vertex.
            let beside = [sector(frame.faces[0]), sector(frame.faces[1])];
            let far = (0..fan.spokes.len())
                .find(|i| !beside.contains(i))
                .expect("a sector beyond");
            let section = &end.sections[0];
            let mut nodes: Vec<Node> = (0..=s)
                .map(|k| Node::Point {
                    point: k,
                    at: section[k],
                    on: match k {
                        0 => end.legs[0].on,
                        k if k == s => end.legs[1].on,
                        _ => None,
                    },
                })
                .collect();
            let mut sides: Vec<Option<Onto>> = (0..s)
                .map(|k| Some(Onto::Across { frame: index, k }))
                .collect();
            if end.legs[0].on.map(|(edge, _)| edge) != Some(fan.spokes[far].edge) {
                nodes.reverse();
                sides.reverse();
            }
            borders.push((
                far,
                Border {
                    nodes,
                    lead: None,
                    trail: None,
                    sides,
                },
            ));
        }
    }
    for (spoke, border) in &borders {
        distribute(mesh, fan, *spoke, border, turn, end);
    }
}

/// Where an element of a border lies among the faces of its sector.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Slot {
    /// Inside the face with this index, or on the sector's edge it has.
    Face(usize),
    /// On the passive edge with this index, between the faces with this index and the next.
    On(usize),
}

/// Writes into `end` what the faces of the sector of `spoke` take from `border`, with a point
/// where it crosses each passive edge.
fn distribute(
    mesh: &EditableMesh,
    fan: &Fan,
    spoke: usize,
    border: &Border,
    turn: f64,
    end: &mut End,
) {
    let sector = &fan.spokes[spoke];
    let faces: Vec<usize> = fan.faces(spoke).collect();
    let last = faces.len() - 1;
    let normal = sector.normal;
    // The angle of a direction around the vertex, from the edge that starts the sector, the
    // way the faces follow each other.
    let start = point(mesh, sector.other) - fan.position;
    let angle = |x: DVec3| {
        let a = fan::turn(x, start, normal);
        // Just before the first edge of the sector, not near a whole turn.
        if a > (sector.angle + TAU) * 0.5 {
            a - TAU
        } else {
            a
        }
    };
    let passive: Vec<(usize, Id, DVec3)> = sector
        .passive
        .iter()
        .map(|p| {
            let to = point(mesh, p.other) - fan.position;
            (p.edge, p.other, to.normalize())
        })
        .collect();
    let through: Vec<f64> = passive.iter().map(|p| angle(p.2)).collect();
    let mut slots: Vec<Option<Slot>> = vec![None; border.nodes.len()];
    let first_edge = sector.edge;
    let last_edge = fan.spokes[fan.next(spoke)].edge;
    // The elements in the order of the fan: (key along the border, slot, mark), with the
    // border's nodes at odd keys and what lies between them at the even ones.
    let mut elements: Vec<((usize, f64), Slot, Mark)> = Vec::new();
    for (j, &(edge, other, direction)) in passive.iter().enumerate() {
        // Through a point of the section.
        let on_node = border.nodes.iter().position(|n| match *n {
            Node::Point { at, .. } => at.length() > 0. && at.angle_between(direction) <= turn,
            Node::Vertex => false,
        });
        if let Some(i) = on_node {
            slots[i] = Some(Slot::On(j));
            if let Node::Point { at, .. } = border.nodes[i] {
                end.passing.push((edge, other, at.length()));
            }
            continue;
        }
        let Some((key, at, onto)) = cross(border, direction, normal) else {
            // In the part of the sector the end keeps.
            continue;
        };
        let length = at.length();
        let index = end.crossings.len();
        end.crossings.push(Crossing { at, edge, onto });
        end.passing.push((edge, other, length));
        elements.push((
            key,
            Slot::On(j),
            Mark::Point {
                point: Point::Crossing(index),
                on: Some((edge, length)),
            },
        ));
    }
    // The slot of each point of the section: by the edge it lies on, else by its angle.
    for (i, node) in border.nodes.iter().enumerate() {
        if slots[i].is_some() {
            continue;
        }
        if let Node::Point { at, on, .. } = *node {
            slots[i] = Some(match on {
                Some((edge, _)) if edge == first_edge => Slot::Face(0),
                Some((edge, _)) if edge == last_edge => Slot::Face(last),
                _ => {
                    let a = angle(at);
                    Slot::Face(through.iter().filter(|&&t| t < a).count())
                }
            });
        }
    }
    // The vertex stays in the face of the point beside it, on its side of a passive edge.
    let count = border.nodes.len();
    for i in 0..count {
        if !matches!(border.nodes[i], Node::Vertex) {
            continue;
        }
        let (beside, after) = if i > 0 {
            (slots[i - 1], true)
        } else {
            (slots.get(1).copied().flatten(), false)
        };
        slots[i] = Some(match beside {
            Some(Slot::On(j)) if after => Slot::Face(j + 1),
            Some(Slot::On(j)) => Slot::Face(j),
            Some(Slot::Face(j)) => Slot::Face(j),
            None => Slot::Face(0),
        });
    }
    for (i, node) in border.nodes.iter().enumerate() {
        let slot = slots[i].expect("a slot for each node");
        let mark = match *node {
            Node::Point { point, on, at } => Mark::Point {
                point: Point::Section(point),
                on: match slot {
                    Slot::On(j) => Some((passive[j].0, at.length())),
                    Slot::Face(_) => on,
                },
            },
            Node::Vertex => Mark::Kept,
        };
        elements.push(((2 * i + 1, 0.), slot, mark));
    }
    elements.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)));
    let mut lists: Vec<Vec<Mark>> = vec![Vec::new(); faces.len()];
    for (_, slot, mark) in elements {
        match slot {
            Slot::Face(j) => lists[j.min(last)].push(mark),
            Slot::On(j) => {
                lists[j].push(mark.clone());
                lists[j + 1].push(mark);
            }
        }
    }
    for (face, list) in faces.into_iter().zip(lists) {
        if !list.is_empty() {
            end.faces.push((face, list));
        }
    }
}

/// Where the passive edge in `direction` from the vertex crosses `border`: the key of the
/// crossing along the border (as in [`distribute`]), the point, and the side of the strips it
/// lies on. None when it runs where the end keeps the vertex.
fn cross(border: &Border, direction: DVec3, normal: DVec3) -> Option<((usize, f64), DVec3, Onto)> {
    // `direction · λ = from + t · along`, in the plane of the sector.
    let meet = |from: DVec3, along: DVec3| -> Option<(f64, f64)> {
        let below = direction.cross(along).dot(normal);
        if below.abs() < 1e-12 {
            return None;
        }
        let lambda = from.cross(along).dot(normal) / below;
        let t = (direction * lambda - from).dot(along) / along.length_squared();
        (lambda > 0.).then_some((lambda, t))
    };
    let at = |i: usize| match border.nodes.get(i) {
        Some(&Node::Point { at, .. }) => Some(at),
        _ => None,
    };
    let count = border.nodes.len();
    if let (Some(ray), Some(from)) = (border.lead, at(0))
        && let Some((lambda, t)) = meet(from, ray.direction)
        && t > 0.
    {
        // Far along the strip first.
        return Some(((0, -t), direction * lambda, ray.onto));
    }
    for i in 0..count.saturating_sub(1) {
        let (Some(a), Some(b), Some(Some(onto))) = (at(i), at(i + 1), border.sides.get(i)) else {
            continue;
        };
        if let Some((lambda, t)) = meet(a, b - a)
            && t > 0.
            && t < 1.
        {
            return Some(((2 * i + 2, t), direction * lambda, *onto));
        }
    }
    if let (Some(ray), Some(from)) = (border.trail, count.checked_sub(1).and_then(at))
        && let Some((lambda, t)) = meet(from, ray.direction)
        && t > 0.
    {
        return Some(((2 * count, t), direction * lambda, ray.onto));
    }
    None
}
