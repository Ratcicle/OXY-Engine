//! The analysis of a bevel by strips, in f64 and without building anything: the cross-section
//! of each rounded edge (`Frame`), how each end finishes (`End`: a join of two rounded edges, a
//! slide onto the edges beside it, a floor or a step), which path the bevel takes (`Route`)
//! and the widths past which an end stops fitting (`Limit`).
//!
//! Around each end, a run of coplanar faces (a sector) counts as one face: the fans the ends
//! are read from are merged ([`Fan::merged`]), and `sectors` cuts the flat edges inside a
//! sector where the new border passes.
//!
//! Once the kind of every end is fixed, every new point is `vertex + width * c` with `c` fixed:
//! the planes the ends lie in do not move with the width, and each limit is a ratio. The kinds
//! and the route depend on the topology, the angles and the symmetry of the piece only, so
//! dragging the width never changes the path; at one width, a slide that no longer fits turns
//! its end into a step. The thresholds that tell straight, square, behind and symmetric apart
//! widen to the f32 rounding of the positions, so where the piece sits and how small it is
//! do not change them either.
use super::{
    super::{
        ComponentId as Id, EditableMesh,
        selection::{Mode, Selection},
    },
    Refusal, clip,
    fan::{self, Fan, point},
    sectors::{self, Crossing, Insert, Mark},
};
use glam::{DVec2, DVec3};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

/// The inner angles of a face at the end within which a side slides onto the edge beside it:
/// 2° from straight, as Blender's `BEVEL_EPSILON_ANG`, on both sides.
const SLIDE_MIN: f64 = 2. * PI / 180.;
const SLIDE_MAX: f64 = 178. * PI / 180.;
/// The least a rounded edge may cross the plane its end lies in (|m·d|): below it the section
/// carried along the edge onto the plane runs off far away.
const CROSSING: f64 = 0.1;
/// How far from perpendicular to the rounded edge the edge beside a step may be and still be
/// the one its leg slides along.
const PERPENDICULAR: f64 = 1e-4;
/// How far in front of the plane of a step the edges around it may reach, for each unit of
/// their length.
const BEHIND: f64 = 1e-4;
/// How far apart, for each unit of width, the sections of two rounded edges may be on the plane
/// they meet in and still be welded.
const SYMMETRIC: f64 = 1e-5;
/// How many times the f32 rounding of the positions those three thresholds allow for: a
/// direction measured at a vertex turns by up to the rounding over the shortest edge there.
const ROUNDING: f64 = 16.;

/// Two rounded edges meet on a concave corner between faces of different slopes.
pub(super) const UNEVEN_JOIN: &str = "As duas arestas se encontram numa quina côncava entre faces de inclinações diferentes, e a junção não ficaria plana. Arredonde uma de cada vez.";
/// A vertex the strips cannot round and the clip is not asked to.
pub(super) const JUNCTION_UNSUPPORTED: &str = "Esta junção de arestas arredondadas ainda não tem arredondamento limpo. Arredonde essas arestas em operações separadas.";

/// The cross-section of one rounded edge, at unit width: the bevel scales it by the width.
#[derive(Clone, Debug)]
pub(super) struct Frame {
    pub id: Id,
    /// The index of the edge among the edges of the mesh.
    pub edge: usize,
    pub ends: [Id; 2],
    pub points: [DVec3; 2],
    /// Unit, from `ends[0]` to `ends[1]`.
    pub direction: DVec3,
    pub length: f64,
    /// The two faces, A and B, in the order the edge lists them.
    pub faces: [usize; 2],
    pub normals: [DVec3; 2],
    /// Into each face, perpendicular to the edge.
    pub inward: [DVec3; 2],
    /// Between the two normals (read by the tests).
    #[allow(dead_code)]
    pub angle: f64,
    /// The points of the profile, from the edge, at unit width: on the circle tangent to both
    /// faces one unit from the edge, from `inward[0]` (k = 0, on A) to `inward[1]` (k = s, on
    /// B), the corners of the chords the clip rounds with.
    pub profile: Vec<DVec3>,
    /// The point of the circle halfway between the faces.
    pub middle: DVec3,
}

impl Frame {
    /// The frame of `edge`. None when the clip refuses the edge itself: loose, flat or concave.
    fn new(mesh: &EditableMesh, id: Id, edge: usize, segments: u32) -> Option<Self> {
        // The clip's own test, in f32, first: an edge it refuses stays its to refuse, with the
        // message of today, even where f64 normals would tell flat or concave otherwise.
        if !clip::rounds(mesh, edge) {
            return None;
        }
        let [(first, _), (second, _)] = mesh.prepared().incident_faces[edge][..] else {
            return None;
        };
        let faces = [first, second];
        let normals = faces.map(|f| fan::face_normal(mesh, f));
        let dot = normals[0].dot(normals[1]).clamp(-1., 1.);
        let angle = dot.acos();
        if !(fan::FLAT..=PI - fan::FLAT).contains(&angle) || !fan::convex(mesh, edge, normals) {
            return None;
        }
        let ends = mesh.data().edges[edge].vertices;
        let points = ends.map(|v| point(mesh, v));
        let length = points[0].distance(points[1]);
        let direction = (points[1] - points[0]) / length;
        let mut inward = [DVec3::ZERO; 2];
        for (i, &face) in faces.iter().enumerate() {
            let (from, to) = fan::side(mesh, edge, face)?;
            inward[i] = normals[i].cross(to - from).normalize();
        }
        // The circle of the clip, at unit width.
        let radius = 1. / (angle * 0.5).tan();
        let center = -(normals[0] + normals[1]) * radius / (1. + dot);
        let tangent = (normals[1] - normals[0] * dot).normalize();
        let on_circle =
            |theta: f64| center + (normals[0] * theta.cos() + tangent * theta.sin()) * radius;
        let s = segments as usize;
        let mut profile: Vec<DVec3> = (0..=s)
            .map(|k| on_circle(angle * k as f64 / s as f64))
            .collect();
        // Exact where the profile touches the faces.
        profile[0] = inward[0];
        profile[s] = inward[1];
        Some(Self {
            id,
            edge,
            ends,
            points,
            direction,
            length,
            faces,
            normals,
            inward,
            angle,
            profile,
            middle: on_circle(angle * 0.5),
        })
    }
    /// The index into `profile` of the point `k` from the side of `face`: its own inverse.
    pub(super) fn counted_from(&self, face: usize, k: usize) -> usize {
        if face == self.faces[0] {
            k
        } else {
            self.profile.len() - 1 - k
        }
    }
    /// Which of the two faces `face` is.
    fn side_of(&self, face: usize) -> usize {
        usize::from(face != self.faces[0])
    }
    /// `c`, a point of the section, carried along the edge onto the plane through the end with
    /// `normal`.
    pub(super) fn onto(&self, c: DVec3, normal: DVec3) -> DVec3 {
        c - self.direction * (normal.dot(c) / normal.dot(self.direction))
    }
    fn section(&self, normal: DVec3) -> Vec<DVec3> {
        self.profile.iter().map(|&c| self.onto(c, normal)).collect()
    }
    /// Along the edge, from `vertex` toward its other end.
    pub(super) fn leaving(&self, vertex: Id) -> DVec3 {
        if vertex == self.ends[0] {
            self.direction
        } else {
            -self.direction
        }
    }
    /// The other end of the edge.
    pub(super) fn across(&self, vertex: Id) -> Id {
        if vertex == self.ends[0] {
            self.ends[1]
        } else {
            self.ends[0]
        }
    }
}

/// How far a leg slides along an edge that makes `angle` with the rounded one, at unit width:
/// the point there is one unit from the rounded edge.
pub(super) fn slide(angle: f64) -> f64 {
    1. / angle.sin()
}

/// Where the two lines one unit inside a face from two of its sides meet, from the corner they
/// share: `inward` are the two directions into the face, perpendicular to each side. On the
/// bisector, `1 / sin(φ/2)` from the corner, for any inner angle φ, reflex ones too.
pub(super) fn meet(inward: [DVec3; 2]) -> Option<DVec3> {
    let below = 1. + inward[0].dot(inward[1]);
    (below > 1e-9).then(|| (inward[0] + inward[1]) / below)
}

/// Which path a bevel takes. It depends on the selection and the shape of the piece only,
/// never on the width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Route {
    /// Strips along each rounded edge, with ends built on purpose.
    Strips,
    /// The clip, as before the strips, for the whole operation.
    Cuts(Cause),
}

/// Why a bevel goes to the clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Cause {
    /// Vertices are rounded.
    Vertices,
    /// The clip refuses this selected edge itself (missing, repeated, loose, flat, concave),
    /// with the message and in the order of today.
    Edge(Id),
    /// Three or more rounded edges meet at this vertex.
    Knot(Id),
    /// Two rounded edges meet at this vertex without one sector between them and one edge
    /// across.
    Apart(Id),
    /// Two rounded edges meet at this convex vertex, but their sections are not each other's
    /// mirror on the plane between them: the clip miters them.
    Uneven(Id),
    /// The rounded edge ends here among more sectors than the strips build an end for.
    Unbuilt(Id),
}

/// What an end does with the vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// Two rounded edges weld their sections on the plane between them, and the vertex goes.
    Join { concave: bool },
    /// Two rounded edges in line, between the same two sectors, weld their sections on the
    /// plane square to them, and the vertex goes (an edge a loop cut split).
    Through,
    /// Both legs slide onto the edges beside the end, the sector beyond takes the arc, and the
    /// vertex goes (the end of an edge of a cube).
    Slide,
    /// Both legs slide onto the edges beside the end, which run on a floor around the rounded
    /// edge (the sector beyond lies outside the arc): the vertex stays, and a new face of that
    /// floor closes the end (the foot of a block risen from a wider one).
    Floor,
    /// A leg cannot slide: the end closes with a new flat face, and the vertex stays.
    Step,
}

/// Why an end steps, for the notes to agents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum StepWhy {
    /// The edge beside it goes on nearly straight.
    NearlyStraight,
    /// The edge beside it turns in.
    TurnsIn,
    /// The slide would not fit on this edge.
    SlideTooLong(Id),
}

/// Where one leg of an end goes, at unit width, from the vertex.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Leg {
    /// The face of the fan whose corner it takes or joins.
    pub face: usize,
    pub at: DVec3,
    /// The edge it slides along and how far, at unit width; none for a point inside the face.
    pub on: Option<(usize, f64)>,
    /// Which point of the first section it is.
    pub point: usize,
}

/// How one vertex of the selection ends, at one width.
#[derive(Clone, Debug)]
pub(super) struct End {
    pub vertex: Id,
    pub position: DVec3,
    pub kind: Kind,
    /// The rounded edges that end here, as indices into the frames, in the order of the
    /// selection.
    pub frames: Vec<usize>,
    /// Of the plane the end lies in, through the vertex.
    pub normal: DVec3,
    pub legs: Vec<Leg>,
    /// For each frame, the points of the end at unit width from the vertex, in the order of its
    /// profile: on the plane, each on the line along the edge through its profile point. A join
    /// gives both frames the same points, those of the first.
    pub sections: Vec<Vec<DVec3>>,
    pub why: Option<StepWhy>,
    /// For a join, which point of the first section each point of the second one is.
    pub welds: Vec<usize>,
    /// What each face around the vertex that changes puts in its place, in the order of the
    /// face (filled by [`sectors::place`]).
    pub faces: Vec<(usize, Vec<Mark>)>,
    /// The points that slide onto an edge whose end stays, for the faces there that keep it.
    pub inserted: Vec<Insert>,
    /// The new points where the border crosses the flat edges inside the sectors.
    pub crossings: Vec<Crossing>,
    /// Every new point on a flat edge, crossings and points of the section that lie on one: the
    /// edge, its other end and how far along it, at unit width.
    pub passing: Vec<(usize, Id, f64)>,
}

impl End {
    /// Whether the vertex stays, with a new face closing the end.
    pub(super) fn keeps_vertex(&self) -> bool {
        matches!(self.kind, Kind::Step | Kind::Floor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LimitKind {
    /// The rounding would reach a vertex of the piece.
    Reach,
    /// The rounding would overlap itself: a strip that vanishes, or two that touch.
    Overlap,
}

/// A width the bevel goes past, found by the analysis alone.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Limit {
    pub kind: LimitKind,
    /// The selected edge whose end or strip stops.
    pub component: Id,
    /// The vertex of the piece it would reach.
    pub reached: Option<Id>,
    /// The other selected edges whose rounding it would meet.
    pub others: Vec<Id>,
    /// The widest bevel this limit lets through, when some width does.
    pub fits: Option<f64>,
}

/// The analysis at one width.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub width: f64,
    /// One for each vertex of the selection the strips end, in the order they first appear.
    pub ends: Vec<End>,
    /// The limits the width goes past, ends first, then strips in the order of the selection.
    pub limits: Vec<Limit>,
    /// The first selected edge with an end only the strips round: a step, or an end next to a
    /// concave fold. The clip's refusals say so when the bevel goes to it.
    pub strips_only: Option<Id>,
}

/// One side of a lone end: the face beside the rounded edge and the other edge of its sector at
/// the end.
#[derive(Clone, Debug)]
struct Side {
    face: usize,
    /// The sector of `face`, a spoke of the merged fan.
    spoke: usize,
    edge: usize,
    /// The other end of `edge`.
    other: Id,
    /// Unit, along `edge` from the vertex.
    direction: DVec3,
    length: f64,
    /// The inner angle of the sector at the vertex.
    angle: f64,
    /// Into the face, perpendicular to the rounded edge.
    inward: DVec3,
}

impl Side {
    fn slides(&self) -> bool {
        (SLIDE_MIN..=SLIDE_MAX).contains(&self.angle)
    }
    fn leg(&self, point: usize) -> Leg {
        let length = slide(self.angle);
        Leg {
            face: self.face,
            at: self.direction * length,
            on: Some((self.edge, length)),
            point,
        }
    }
    /// Why a side that does not slide steps.
    fn bend(&self) -> StepWhy {
        if self.angle > PI + SLIDE_MIN {
            StepWhy::TurnsIn
        } else {
            StepWhy::NearlyStraight
        }
    }
}

/// The end of one rounded edge that meets no other.
#[derive(Clone, Debug)]
struct Lone {
    frame: usize,
    /// On the faces of the frame, in its order.
    sides: [Side; 2],
    /// The normal of the sector beyond: when both sides can slide.
    far: Option<DVec3>,
    /// Whether the sector beyond is a floor around the end, outside the arc, and not the
    /// corner that takes it.
    floor: bool,
    /// The side that steps although both could slide by their angles, because the face beyond
    /// runs nearly along the rounded edge (the side whose angle is farthest from square).
    square: Option<usize>,
}

impl Lone {
    /// Whether side `x` slides when its slide fits: by its angle, and not the square one.
    fn could(&self, x: usize) -> bool {
        self.sides[x].slides() && self.square != Some(x)
    }
}

/// Two rounded edges meeting with one sector between them (the cap) and one edge across.
#[derive(Clone, Debug)]
struct Join {
    /// In the order of the selection.
    frames: [usize; 2],
    /// The sector, as its spoke.
    cap: usize,
    /// The face of each frame in the cap.
    caps: [usize; 2],
    /// The other face of each.
    walls: [usize; 2],
    /// The edge between the walls, which both wall legs slide along.
    between: usize,
    other: Id,
    direction: DVec3,
    length: f64,
    concave: bool,
    /// The cap's leg, at unit width.
    meet: DVec3,
    /// How far the walls' legs slide along `between`.
    slide: f64,
    normal: DVec3,
    sections: [Vec<DVec3>; 2],
}

/// What the strips make of one vertex of the selection.
#[derive(Clone, Debug)]
enum Shape {
    /// Three or more rounded edges: the clip's.
    Knot,
    /// The faces around it do not close into one ring.
    Unsupported,
    /// The clip's, for the reason in the route.
    Cut,
    /// Two rounded edges that cannot be welded on a concave corner.
    Uneven,
    Lone(Box<Lone>),
    Join(Box<Join>),
    Through(Box<Through>),
}

/// Two rounded edges in line at a vertex with two sectors around it, each with a face of both.
#[derive(Clone, Debug)]
struct Through {
    /// In the order of the selection.
    frames: [usize; 2],
    /// The sector of each face of the first edge, as its spoke.
    sectors: [usize; 2],
    /// The face of the second edge beside the first face of the first one.
    beside: usize,
    /// Along the edges, away from the vertex along the first.
    normal: DVec3,
    sections: [Vec<DVec3>; 2],
}

#[derive(Clone, Debug)]
struct Touched {
    vertex: Id,
    position: DVec3,
    /// The frames that end here, in the order of the selection.
    frames: Vec<usize>,
    /// Merged: one spoke for each sector.
    fan: Option<Fan>,
    /// How far, in radians, the f32 rounding of the positions may turn a direction measured
    /// here, times `ROUNDING`.
    jitter: f64,
    shape: Shape,
}

impl Touched {
    /// Whether an edge around the vertex folds in.
    fn concave(&self) -> bool {
        self.fan
            .as_ref()
            .is_some_and(|fan| fan.spokes.iter().any(|s| !s.convex))
    }
}

/// The `jitter` at the vertex of `fan`, whose coordinates are rounded to f32 with up to
/// `noise` of error.
fn jitter(mesh: &EditableMesh, fan: &Fan, noise: f64) -> f64 {
    let shortest = fan
        .spokes
        .iter()
        .map(|s| point(mesh, s.other).distance(fan.position))
        .fold(f64::INFINITY, f64::min);
    if shortest > 0. && shortest.is_finite() {
        ROUNDING * noise / shortest
    } else {
        0.
    }
}

/// What does not depend on the width: the frames, the fans, the shape of each end and the
/// route.
#[derive(Clone, Debug)]
pub(super) struct Analysis {
    pub route: Route,
    pub segments: u32,
    /// One for each selected edge, in the order of the selection: none for vertices or when an
    /// edge is the clip's to refuse.
    pub frames: Vec<Frame>,
    touched: Vec<Touched>,
}

impl Analysis {
    /// The analysis of rounding `selection` with `segments`, after the preconditions of the
    /// bevel passed. Refused only when it goes to the strips and a vertex cannot be ended.
    pub(super) fn new(
        mesh: &EditableMesh,
        selection: &Selection,
        segments: u32,
    ) -> Result<Self, Refusal> {
        let mut analysis = Self {
            route: Route::Strips,
            segments,
            frames: Vec::new(),
            touched: Vec::new(),
        };
        if selection.mode != Mode::Edge {
            analysis.route = Route::Cuts(Cause::Vertices);
            return Ok(analysis);
        }
        let mut seen = BTreeSet::new();
        for &id in &selection.ids {
            let frame = mesh
                .prepared()
                .edges
                .get(&id)
                .filter(|_| seen.insert(id))
                .and_then(|&edge| Frame::new(mesh, id, edge, segments));
            let Some(frame) = frame else {
                analysis.route = Route::Cuts(Cause::Edge(id));
                analysis.frames.clear();
                return Ok(analysis);
            };
            analysis.frames.push(frame);
        }
        let mut order = Vec::new();
        let mut at = BTreeMap::<Id, Vec<usize>>::new();
        for (i, frame) in analysis.frames.iter().enumerate() {
            for v in frame.ends {
                at.entry(v)
                    .or_insert_with(|| {
                        order.push(v);
                        Vec::new()
                    })
                    .push(i);
            }
        }
        let edges = fan::edges_at(mesh, &order);
        // The error of an f32 coordinate of the piece, at most.
        let noise = mesh.prepared().bounds.map_or(0., |(min, max)| {
            f64::from(min.abs().max(max.abs()).max_element()) * f64::from(f32::EPSILON)
        });
        let frames = &analysis.frames;
        let mut cause = None;
        let mut refusal = None;
        let mut touched = Vec::with_capacity(order.len());
        for &vertex in &order {
            let here = at[&vertex].clone();
            let fan = if here.len() < 3 {
                fan::around(mesh, vertex, &edges[&vertex])
            } else {
                None
            };
            // Every edge counts for the jitter, flat ones too; the ends read the sectors.
            let jitter = fan.as_ref().map_or(0., |fan| jitter(mesh, fan, noise));
            let fan = fan.map(|fan| fan.merged());
            let shape = match (&fan, here.len()) {
                (_, 3..) => Err(Cause::Knot(vertex)),
                (None, _) => Ok(Shape::Unsupported),
                (Some(fan), 2) => join(mesh, fan, frames, [here[0], here[1]], jitter),
                (Some(fan), _) => lone(mesh, fan, frames, here[0]),
            };
            let shape = shape.unwrap_or_else(|why| {
                cause.get_or_insert(why);
                if here.len() >= 3 {
                    Shape::Knot
                } else {
                    Shape::Cut
                }
            });
            let text = match shape {
                Shape::Unsupported => Some(JUNCTION_UNSUPPORTED),
                Shape::Uneven => Some(UNEVEN_JOIN),
                _ => None,
            };
            if let Some(text) = text
                && refusal.is_none()
            {
                let mut located = Refusal::from(text);
                located.component = Some(frames[here[0]].id);
                located.reached_from = here[1..].iter().map(|&f| frames[f].id).collect();
                refusal = Some(located);
            }
            touched.push(Touched {
                vertex,
                position: point(mesh, vertex),
                frames: here,
                fan,
                jitter,
                shape,
            });
        }
        analysis.touched = touched;
        if let Some(cause) = cause {
            analysis.route = Route::Cuts(cause);
        } else if let Some(refusal) = refusal {
            return Err(refusal);
        }
        Ok(analysis)
    }

    /// The ends and the limits at `width`, with the `tolerance` of the bevel. In the clip's
    /// route only what tells the clip's refusals apart: the ends of the vertices the strips
    /// could have built.
    pub(super) fn at(&self, mesh: &EditableMesh, width: f64, tolerance: f64) -> Plan {
        let room = Room::new(self, width, 10. * tolerance);
        let mut ends = Vec::new();
        let mut limits = Vec::new();
        let mut strips_only = None;
        for touched in &self.touched {
            let mark = |strips_only: &mut Option<Id>| {
                strips_only.get_or_insert(self.frames[touched.frames[0]].id);
            };
            // By the shape alone, whatever the end does at this width: a concave fold around
            // the vertex (but the foot of a floor, which the clip rounds too), or a side that
            // steps at every width.
            let (by_shape, end) = match &touched.shape {
                Shape::Lone(lone) => (
                    (touched.concave() && !lone.floor) || (0..2).any(|x| !lone.could(x)),
                    self.lone_end(mesh, &room, touched, lone),
                ),
                Shape::Join(join) => (touched.concave(), self.join_end(mesh, &room, touched, join)),
                Shape::Through(through) => (
                    touched.concave(),
                    self.through_end(mesh, &room, touched, through),
                ),
                _ => continue,
            };
            if by_shape {
                mark(&mut strips_only);
            }
            match end {
                Ok(mut end) => {
                    // A step because the slide does not fit at this width.
                    if matches!(end.why, Some(StepWhy::SlideTooLong(_))) {
                        mark(&mut strips_only);
                    }
                    let fan = touched.fan.as_ref().expect("an end has a fan");
                    // A crossing never comes closer to a point of the section than a
                    // thousandth of the width or the gap: the passive edge ends on it.
                    let through = sectors::Through {
                        turn: SYMMETRIC.max(touched.jitter),
                        near: sectors::SNAP.max(room.gap / width),
                    };
                    sectors::place(mesh, fan, &self.frames, &mut end, self.segments, through);
                    ends.push(end);
                }
                Err(limit) => limits.push(limit),
            }
        }
        // The points on each flat edge, from its two ends, keep clear of each other and of its
        // other end, as the slides do on the edges beside an end.
        let mut passing = BTreeMap::<usize, Vec<(usize, Id, f64)>>::new();
        for (n, end) in ends.iter().enumerate() {
            for &(edge, other, length) in &end.passing {
                passing.entry(edge).or_default().push((n, other, length));
            }
        }
        for (edge, uses) in passing {
            let [a, b] = mesh.data().edges[edge].vertices.map(|v| point(mesh, v));
            let free = a.distance(b) - room.gap;
            let total: f64 = uses.iter().map(|u| u.2).sum();
            if width * total <= free {
                continue;
            }
            let (n, other, own) = uses[0];
            let component = self.frames[ends[n].frames[0]].id;
            limits.push(if width * own <= free {
                Limit {
                    kind: LimitKind::Overlap,
                    component,
                    reached: None,
                    others: self.selected_at(other),
                    fits: Some(free / total),
                }
            } else {
                Limit {
                    kind: LimitKind::Reach,
                    component,
                    reached: Some(other),
                    others: Vec::new(),
                    fits: Some(free / own).filter(|f| *f > 0.),
                }
            });
        }
        // A strip vanishes where the points of its two ends pass each other along it.
        let index: BTreeMap<Id, usize> = ends
            .iter()
            .enumerate()
            .map(|(i, e)| (e.vertex, i))
            .collect();
        for (i, frame) in self.frames.iter().enumerate() {
            let (Some(&first), Some(&second)) =
                (index.get(&frame.ends[0]), index.get(&frame.ends[1]))
            else {
                continue;
            };
            let section = |end: &End| {
                let k = end.frames.iter().position(|&f| f == i).expect("its frame");
                end.sections[k].clone()
            };
            let shrink = section(&ends[first])
                .iter()
                .zip(section(&ends[second]))
                .map(|(a, b)| (*a - b).dot(frame.direction))
                .fold(f64::NEG_INFINITY, f64::max);
            if frame.length - width * shrink < room.gap {
                let others = [first, second]
                    .iter()
                    .flat_map(|&e| &ends[e].frames)
                    .filter(|&&f| f != i)
                    .map(|&f| self.frames[f].id)
                    .collect();
                limits.push(Limit {
                    kind: LimitKind::Overlap,
                    component: frame.id,
                    reached: None,
                    others,
                    fits: (shrink > 0.).then(|| (frame.length - room.gap) / shrink),
                });
            }
        }
        Plan {
            width,
            ends,
            limits,
            strips_only,
        }
    }

    /// The vertices and faces the strips add with `plan`, as casos.md counts them: each end
    /// adds the points of its section, less the vertex when it goes, and a point on each flat
    /// edge it cuts off a point of its own, and each strip adds its faces, one per segment, and
    /// each step or floor its closing face.
    // The plan for the card and the agents (stage 5) reports these; the tests check them now.
    #[allow(dead_code)]
    pub(super) fn counts(&self, plan: &Plan) -> (isize, isize) {
        let s = self.segments as isize;
        let steps = plan.ends.iter().filter(|e| e.keeps_vertex()).count() as isize;
        let crossings: usize = plan.ends.iter().map(|e| e.crossings.len()).sum();
        (
            plan.ends.len() as isize * s + steps + crossings as isize,
            self.frames.len() as isize * s + steps,
        )
    }

    /// Whether three or more selected edges meet at some vertex.
    pub(super) fn has_knot(&self) -> bool {
        self.touched.iter().any(|t| matches!(t.shape, Shape::Knot))
    }

    /// The selected edges that end at `vertex`.
    fn selected_at(&self, vertex: Id) -> Vec<Id> {
        self.touched
            .iter()
            .find(|t| t.vertex == vertex)
            .map(|t| t.frames.iter().map(|&f| self.frames[f].id).collect())
            .unwrap_or_default()
    }

    fn lone_end(
        &self,
        mesh: &EditableMesh,
        room: &Room,
        touched: &Touched,
        lone: &Lone,
    ) -> Result<End, Limit> {
        let frame = &self.frames[lone.frame];
        let fan = touched.fan.as_ref().expect("a lone end has a fan");
        let s = self.segments as usize;
        let could = [0, 1].map(|x| lone.could(x));
        let slides = [0, 1].map(|x| could[x] && !room.overfull(lone.sides[x].edge));
        let end = |kind, normal, legs: Vec<Leg>, why| {
            let mut section = frame.section(normal);
            section[0] = legs[0].at;
            section[s] = legs[1].at;
            End {
                vertex: touched.vertex,
                position: touched.position,
                kind,
                frames: vec![lone.frame],
                normal,
                legs,
                sections: vec![section],
                why,
                welds: Vec::new(),
                faces: Vec::new(),
                inserted: Vec::new(),
                crossings: Vec::new(),
                passing: Vec::new(),
            }
        };
        if slides == [true, true] {
            let normal = lone
                .far
                .expect("both sides slide only with a sector beyond");
            let legs = vec![lone.sides[0].leg(0), lone.sides[1].leg(s)];
            let kind = if lone.floor { Kind::Floor } else { Kind::Slide };
            return Ok(end(kind, normal, legs, None));
        }
        let step = usize::from(slides[0]);
        let side = &lone.sides[step];
        // The plane of the step fails the same way at every width, since its legs do not
        // depend on it: a width fixes it only below the one where an overfull side slides
        // again, and the end is a slide or another step there.
        let unplaned = |reached: Id| match (0..2).find(|&x| could[x] && !slides[x]) {
            Some(x) => self.blocked(mesh, room, touched, frame, &lone.sides[x], true),
            None => Limit {
                kind: LimitKind::Reach,
                component: frame.id,
                reached: Some(reached),
                others: Vec::new(),
                fits: None,
            },
        };
        let toward = frame.leaving(touched.vertex);
        let mut legs = Vec::with_capacity(2);
        for (x, side) in lone.sides.iter().enumerate() {
            let point = if x == 0 { 0 } else { s };
            if slides[x] {
                legs.push(side.leg(point));
                continue;
            }
            // Along an edge square to the rounded one, the perpendicular is the slide that did
            // not fit.
            let along = side.direction.dot(toward).abs() <= PERPENDICULAR.max(touched.jitter)
                && side.direction.dot(side.inward) > 0.;
            let drawn = Drawn::new(mesh, fan, side.spoke);
            let at = drawn.flat(side.inward * room.width);
            if along
                || drawn
                    .clear(at, room.gap, &[frame.across(touched.vertex)])
                    .is_err()
            {
                return Err(self.blocked(mesh, room, touched, frame, side, could[x]));
            }
            legs.push(Leg {
                face: side.face,
                at: side.inward,
                on: None,
                point,
            });
        }
        let Some(mut normal) = legs[0].at.cross(legs[1].at).try_normalize() else {
            return Err(unplaned(side.other));
        };
        if normal.dot(toward) < 0. {
            normal = -normal;
        }
        if normal.dot(frame.direction).abs() < CROSSING {
            return Err(unplaned(side.other));
        }
        // The corner beyond the plane of the step stays whole: every other edge around the
        // vertex lies behind it. The flat edges in the sectors of the two sides are cut where
        // the strip passes instead.
        let used: Vec<usize> = (0..2)
            .filter(|&x| slides[x])
            .map(|x| lone.sides[x].edge)
            .collect();
        let beside = [lone.sides[0].spoke, lone.sides[1].spoke];
        let behind = BEHIND.max(touched.jitter);
        let ahead = fan
            .spokes
            .iter()
            .enumerate()
            .flat_map(|(i, spoke)| {
                let passive = if beside.contains(&i) {
                    &[][..]
                } else {
                    &spoke.passive[..]
                };
                std::iter::once((spoke.edge, spoke.other))
                    .chain(passive.iter().map(|p| (p.edge, p.other)))
            })
            .find(|&(edge, other)| {
                let f = point(mesh, other) - touched.position;
                edge != frame.edge && !used.contains(&edge) && f.dot(normal) > behind * f.length()
            });
        if let Some((_, other)) = ahead {
            return Err(unplaned(other));
        }
        let why = if could[step] {
            StepWhy::SlideTooLong(mesh.data().edges[side.edge].id)
        } else {
            side.bend()
        };
        Ok(end(Kind::Step, normal, legs, Some(why)))
    }

    /// The limit of a lone end whose `side` has no leg at the width: its slide does not fit,
    /// or its perpendicular does not stay clear. A width it offers is always below the one
    /// refused.
    fn blocked(
        &self,
        mesh: &EditableMesh,
        room: &Room,
        touched: &Touched,
        frame: &Frame,
        side: &Side,
        could: bool,
    ) -> Limit {
        let reach = |fits: Option<f64>| Limit {
            kind: LimitKind::Reach,
            component: frame.id,
            reached: Some(side.other),
            others: Vec::new(),
            fits: fits.filter(|f| *f > 0.),
        };
        if could && room.overfull(side.edge) {
            let own = slide(side.angle);
            let free = side.length - room.gap;
            if room.width * own <= free {
                // It would fit alone: it meets the slides from the other end of that edge.
                return Limit {
                    kind: LimitKind::Overlap,
                    component: frame.id,
                    reached: None,
                    others: self.selected_at(side.other),
                    fits: Some(free / room.total(side.edge, 0)),
                };
            }
            return reach(Some(free / own));
        }
        // How far the perpendicular goes into the face before it reaches another side. When
        // that is past the width refused, something else stopped it, and no estimate is made.
        let fan = touched.fan.as_ref().expect("a lone end has a fan");
        let drawn = Drawn::new(mesh, fan, side.spoke);
        reach(
            drawn
                .room(drawn.flat(side.inward))
                .map(|width| width - room.gap)
                .filter(|f| *f < room.width),
        )
    }

    fn join_end(
        &self,
        mesh: &EditableMesh,
        room: &Room,
        touched: &Touched,
        join: &Join,
    ) -> Result<End, Limit> {
        let first = &self.frames[join.frames[0]];
        let free = join.length - room.gap;
        if room.overfull(join.between) && room.width * room.total(join.between, 1) > free {
            return Err(if room.width * join.slide <= free {
                Limit {
                    kind: LimitKind::Overlap,
                    component: first.id,
                    reached: None,
                    others: self.selected_at(join.other),
                    fits: Some(free / room.total(join.between, 1)),
                }
            } else {
                Limit {
                    kind: LimitKind::Reach,
                    component: first.id,
                    reached: Some(join.other),
                    others: Vec::new(),
                    fits: Some(free / join.slide).filter(|f| *f > 0.),
                }
            });
        }
        let fan = touched.fan.as_ref().expect("a join has a fan");
        let drawn = Drawn::new(mesh, fan, join.cap);
        let skip = join.frames.map(|f| self.frames[f].across(touched.vertex));
        if let Err(nearest) = drawn.clear(drawn.flat(join.meet * room.width), room.gap, &skip) {
            // As for a perpendicular: past the width refused, no estimate.
            let fits = drawn
                .room(drawn.flat(join.meet))
                .map(|width| width - room.gap / join.meet.length())
                .filter(|f| *f > 0. && *f < room.width);
            return Err(Limit {
                kind: LimitKind::Reach,
                component: first.id,
                reached: Some(nearest),
                others: Vec::new(),
                fits,
            });
        }
        let second = &self.frames[join.frames[1]];
        let s = self.segments as usize;
        let wall = |face| Leg {
            face,
            at: join.direction * join.slide,
            on: Some((join.between, join.slide)),
            point: first.counted_from(join.caps[0], s),
        };
        Ok(End {
            vertex: touched.vertex,
            position: touched.position,
            kind: Kind::Join {
                concave: join.concave,
            },
            frames: join.frames.to_vec(),
            normal: join.normal,
            legs: vec![
                Leg {
                    face: join.caps[0],
                    at: join.meet,
                    on: None,
                    point: first.counted_from(join.caps[0], 0),
                },
                wall(join.walls[0]),
                wall(join.walls[1]),
            ],
            sections: join.sections.to_vec(),
            why: None,
            welds: (0..=s)
                .map(|j| first.counted_from(join.caps[0], second.counted_from(join.caps[1], j)))
                .collect(),
            faces: Vec::new(),
            inserted: Vec::new(),
            crossings: Vec::new(),
            passing: Vec::new(),
        })
    }

    fn through_end(
        &self,
        mesh: &EditableMesh,
        room: &Room,
        touched: &Touched,
        through: &Through,
    ) -> Result<End, Limit> {
        let first = &self.frames[through.frames[0]];
        let second = &self.frames[through.frames[1]];
        let fan = touched.fan.as_ref().expect("a weld in line has a fan");
        let skip = through
            .frames
            .map(|f| self.frames[f].across(touched.vertex));
        let s = self.segments as usize;
        let mut legs = Vec::with_capacity(2);
        for x in 0..2 {
            // Each leg goes one width into its sector, square to the edges, as a perpendicular.
            let leg = first.inward[x];
            let drawn = Drawn::new(mesh, fan, through.sectors[x]);
            if let Err(nearest) = drawn.clear(drawn.flat(leg * room.width), room.gap, &skip) {
                // As for a perpendicular: past the width refused, no estimate.
                let fits = drawn
                    .room(drawn.flat(leg))
                    .map(|width| width - room.gap)
                    .filter(|f| *f > 0. && *f < room.width);
                return Err(Limit {
                    kind: LimitKind::Reach,
                    component: first.id,
                    reached: Some(nearest),
                    others: Vec::new(),
                    fits,
                });
            }
            legs.push(Leg {
                face: first.faces[x],
                at: leg,
                on: None,
                point: if x == 0 { 0 } else { s },
            });
        }
        Ok(End {
            vertex: touched.vertex,
            position: touched.position,
            kind: Kind::Through,
            frames: through.frames.to_vec(),
            normal: through.normal,
            legs,
            sections: through.sections.to_vec(),
            why: None,
            welds: (0..=s)
                .map(|j| second.counted_from(through.beside, j))
                .collect(),
            faces: Vec::new(),
            inserted: Vec::new(),
            crossings: Vec::new(),
            passing: Vec::new(),
        })
    }
}

/// The slides onto each edge at one width, which decide the legs that fit.
struct Room {
    width: f64,
    /// The margin every new length keeps: ten times the bevel's tolerance.
    gap: f64,
    /// For each edge slid onto: its length and, for each of its ends, the longest slide from
    /// there, of all and of the joins alone, at unit width.
    onto: BTreeMap<usize, (f64, BTreeMap<Id, [f64; 2]>)>,
}

impl Room {
    fn new(analysis: &Analysis, width: f64, gap: f64) -> Self {
        let mut onto = BTreeMap::<usize, (f64, BTreeMap<Id, [f64; 2]>)>::new();
        let mut add = |edge: usize, length: f64, vertex: Id, by: f64, join: bool| {
            let longest = onto
                .entry(edge)
                .or_insert_with(|| (length, BTreeMap::new()))
                .1
                .entry(vertex)
                .or_insert([0.; 2]);
            longest[0] = longest[0].max(by);
            if join {
                longest[1] = longest[1].max(by);
            }
        };
        for touched in &analysis.touched {
            match &touched.shape {
                Shape::Lone(lone) => {
                    for (x, side) in lone.sides.iter().enumerate() {
                        if lone.could(x) {
                            add(
                                side.edge,
                                side.length,
                                touched.vertex,
                                slide(side.angle),
                                false,
                            );
                        }
                    }
                }
                Shape::Join(join) => {
                    add(join.between, join.length, touched.vertex, join.slide, true);
                }
                _ => {}
            }
        }
        Self { width, gap, onto }
    }
    /// The slides onto `edge` from its two ends, at unit width: of all (0) or of the joins (1).
    fn total(&self, edge: usize, which: usize) -> f64 {
        self.onto
            .get(&edge)
            .map_or(0., |(_, ends)| ends.values().map(|by| by[which]).sum())
    }
    /// Whether the slides onto `edge` from its two ends do not fit side by side.
    fn overfull(&self, edge: usize) -> bool {
        self.onto
            .get(&edge)
            .is_some_and(|(length, _)| self.width * self.total(edge, 0) > length - self.gap)
    }
}

/// Lone end: the sides, and whether the sector beyond takes the arc of a slide or is a floor
/// around the end. `fan` is merged.
fn lone(mesh: &EditableMesh, fan: &Fan, frames: &[Frame], at: usize) -> Result<Shape, Cause> {
    let frame = &frames[at];
    let mut sides = Vec::with_capacity(2);
    for &face in &frame.faces {
        let Some(i) = fan.of_face(face) else {
            return Ok(Shape::Unsupported);
        };
        let (here, next) = (&fan.spokes[i], &fan.spokes[fan.next(i)]);
        let (edge, other) = if here.edge == frame.edge {
            (next.edge, next.other)
        } else if next.edge == frame.edge {
            (here.edge, here.other)
        } else {
            return Ok(Shape::Unsupported);
        };
        let to = point(mesh, other) - fan.position;
        sides.push(Side {
            face,
            spoke: i,
            edge,
            other,
            direction: to.normalize(),
            length: to.length(),
            angle: here.angle,
            inward: frame.inward[frame.side_of(face)],
        });
    }
    let sides: [Side; 2] = sides.try_into().expect("two sides");
    let mut shape = Lone {
        frame: at,
        sides,
        far: None,
        floor: false,
        square: None,
    };
    if shape.sides.iter().all(Side::slides) {
        if fan.spokes.len() != 3 {
            return Err(Cause::Unbuilt(fan.vertex));
        }
        let beside = [shape.sides[0].spoke, shape.sides[1].spoke];
        let n = (0..3)
            .find(|i| !beside.contains(i))
            .expect("a third sector");
        let spoke = &fan.spokes[n];
        if spoke.normal.dot(frame.direction).abs() < CROSSING {
            // The sector beyond runs nearly along the edge: the side that runs on nearly
            // straight steps instead.
            let off = |x: usize| (shape.sides[x].angle - PI / 2.).abs();
            shape.square = Some(usize::from(off(1) > off(0)));
        } else {
            // The sector beyond is bounded by the two edges the legs slide along, so it lies in
            // the plane of the end: it takes the arc, or it covers the rest of the turn around
            // the vertex and is a floor the end stands on.
            let middle = frame.onto(frame.middle, spoke.normal);
            shape.floor = !within(mesh, fan, n, middle);
            shape.far = Some(spoke.normal);
        }
    }
    Ok(Shape::Lone(Box::new(shape)))
}

/// Whether the direction `x` from the vertex points into the corner of the sector of spoke `i`.
fn within(mesh: &EditableMesh, fan: &Fan, i: usize, x: DVec3) -> bool {
    let spoke = &fan.spokes[i];
    let next = point(mesh, fan.spokes[fan.next(i)].other) - fan.position;
    let turn = fan::turn(next, x, spoke.normal);
    turn > 0. && turn < spoke.angle
}

/// Two rounded edges at one vertex: welded when their sections mirror each other on the plane
/// between them, within `SYMMETRIC` or the `jitter` of the vertex. `fan` is merged: the cap is
/// the sector both edges have a face in.
fn join(
    mesh: &EditableMesh,
    fan: &Fan,
    frames: &[Frame],
    at: [usize; 2],
    jitter: f64,
) -> Result<Shape, Cause> {
    let apart = Cause::Apart(fan.vertex);
    if fan.spokes.len() == 2 {
        return through(fan, frames, at, jitter).ok_or(apart);
    }
    if fan.spokes.len() != 3 {
        return Err(apart);
    }
    let pair = at.map(|f| &frames[f]);
    let shared = (0..2)
        .flat_map(|x| (0..2).map(move |y| (x, y)))
        .find(|&(x, y)| {
            let sector = fan.of_face(pair[0].faces[x]);
            sector.is_some() && sector == fan.of_face(pair[1].faces[y])
        });
    let Some((x, y)) = shared else {
        return Err(apart);
    };
    let caps = [pair[0].faces[x], pair[1].faces[y]];
    let cap = fan.of_face(caps[0]).expect("a face of the fan");
    let walls = [pair[0].faces[1 - x], pair[1].faces[1 - y]];
    let Some(across) = fan
        .spokes
        .iter()
        .find(|s| s.edge != pair[0].edge && s.edge != pair[1].edge)
    else {
        return Err(apart);
    };
    let concave = !across.convex;
    let uneven = if concave {
        Ok(Shape::Uneven)
    } else {
        Err(Cause::Uneven(fan.vertex))
    };
    let angles = walls.map(|w| fan.spokes[fan.of_face(w).expect("a wall")].angle);
    if !angles.iter().all(|a| (SLIDE_MIN..=SLIDE_MAX).contains(a)) {
        return uneven;
    }
    let Some(meet) = meet([pair[0].inward[x], pair[1].inward[y]]) else {
        return uneven;
    };
    let to = point(mesh, across.other) - fan.position;
    let direction = to.normalize();
    let slides = angles.map(slide);
    let far = direction * slides[0];
    let Some(normal) = meet.cross(far).try_normalize() else {
        return uneven;
    };
    if pair
        .iter()
        .any(|f| normal.dot(f.direction).abs() < CROSSING)
    {
        return uneven;
    }
    let sections = pair.map(|f| f.section(normal));
    let s = sections[0].len() - 1;
    // A turn of the directions by the jitter moves a point `p` of unit width by about
    // jitter · |p|²: 1/sin θ and the carrying onto the plane both grow that way.
    let near = |apart: f64, size: f64| {
        let size = size.max(1.);
        apart <= SYMMETRIC.max(jitter * size * size)
    };
    let symmetric = near((slides[0] - slides[1]).abs(), slides[0].max(slides[1]))
        && (0..=s).all(|k| {
            let a = sections[0][pair[0].counted_from(caps[0], k)];
            let b = sections[1][pair[1].counted_from(caps[1], k)];
            near(a.distance(b), a.length().max(b.length()))
        });
    if !symmetric {
        return uneven;
    }
    // Welded: the points of the first edge, exact on the cap and on the edge across.
    let mut welded = sections[0].clone();
    welded[pair[0].counted_from(caps[0], 0)] = meet;
    welded[pair[0].counted_from(caps[0], s)] = far;
    let second = (0..=s)
        .map(|j| welded[pair[0].counted_from(caps[0], pair[1].counted_from(caps[1], j))])
        .collect();
    Ok(Shape::Join(Box::new(Join {
        frames: at,
        cap,
        caps,
        walls,
        between: across.edge,
        other: across.other,
        direction,
        length: to.length(),
        concave,
        meet,
        slide: slides[0],
        normal,
        sections: [welded, second],
    })))
}

/// Two rounded edges at a vertex with two sectors around it: welded when they run in line and
/// their sections coincide on the plane square to them, within `SYMMETRIC` or the `jitter` of
/// the vertex. Both edges then lie between the two sectors (an edge a loop cut split). `fan` is
/// merged.
fn through(fan: &Fan, frames: &[Frame], at: [usize; 2], jitter: f64) -> Option<Shape> {
    let pair = at.map(|f| &frames[f]);
    let normal = pair[0].leaving(fan.vertex);
    let turn = SYMMETRIC.max(jitter);
    if normal.angle_between(-pair[1].leaving(fan.vertex)) > turn {
        return None;
    }
    let sectors = [0, 1].map(|x| fan.of_face(pair[0].faces[x]));
    let [Some(a), Some(b)] = sectors else {
        return None;
    };
    if a == b {
        return None;
    }
    let beside = pair[1]
        .faces
        .into_iter()
        .find(|&f| fan.of_face(f) == Some(a))?;
    if fan.of_face(pair[1].faces[1 - pair[1].side_of(beside)]) != Some(b) {
        return None;
    }
    // Square to both edges, the two sections are the profiles themselves.
    let first = pair[0].section(normal);
    let s = first.len() - 1;
    let second: Vec<DVec3> = (0..=s)
        .map(|j| first[pair[1].counted_from(beside, j)])
        .collect();
    let own = pair[1].section(normal);
    // As for a join: a turn by the jitter moves a point `p` by about jitter · |p|².
    let near = (0..=s).all(|j| {
        let size = own[j].length().max(1.);
        own[j].distance(second[j]) <= turn * size * size
    });
    near.then(|| {
        Shape::Through(Box::new(Through {
            frames: at,
            sectors: [a, b],
            beside,
            normal,
            sections: [first, second],
        }))
    })
}

/// The faces of a sector in their plane, measured from the vertex: one face, or several split
/// by flat edges, which count as one.
struct Drawn {
    axes: [DVec3; 2],
    /// The corners of the faces, one face after the other.
    points: Vec<DVec2>,
    ids: Vec<Id>,
    /// Where each face starts in `points`, and its corner count.
    faces: Vec<(usize, usize)>,
    /// The sides that are not between two faces of the sector, as indices into `points`.
    sides: Vec<(usize, usize)>,
    vertex: Id,
    /// From the vertex, toward the other ends of the edge after the sector and the edge before
    /// it: the corner of the sector runs from the first to the second.
    next: DVec2,
    previous: DVec2,
}

impl Drawn {
    /// The sector of spoke `i` of the merged `fan`.
    fn new(mesh: &EditableMesh, fan: &Fan, i: usize) -> Self {
        let normal = fan.spokes[i].normal;
        let first = normal.any_orthonormal_vector();
        let axes = [first, normal.cross(first)];
        let flat = |v: Id| {
            let p = point(mesh, v) - fan.position;
            DVec2::new(p.dot(axes[0]), p.dot(axes[1]))
        };
        let (mut points, mut ids, mut faces) = (Vec::new(), Vec::new(), Vec::new());
        for face in fan.faces(i) {
            faces.push((points.len(), mesh.data().faces[face].corners.len()));
            for corner in &mesh.data().faces[face].corners {
                points.push(flat(corner.vertex));
                ids.push(corner.vertex);
            }
        }
        let all: Vec<(usize, usize)> = faces
            .iter()
            .flat_map(|&(start, count)| {
                (0..count).map(move |k| (start + k, start + (k + 1) % count))
            })
            .collect();
        let key = |(i, j): (usize, usize)| {
            let (a, b) = (ids[i], ids[j]);
            if a < b { (a, b) } else { (b, a) }
        };
        let mut uses = BTreeMap::<(Id, Id), usize>::new();
        for &side in &all {
            *uses.entry(key(side)).or_default() += 1;
        }
        let sides = all.iter().copied().filter(|&s| uses[&key(s)] < 2).collect();
        Self {
            axes,
            next: flat(fan.spokes[fan.next(i)].other),
            previous: flat(fan.spokes[i].other),
            points,
            ids,
            faces,
            sides,
            vertex: fan.vertex,
        }
    }
    /// `x`, from the vertex, in the plane of the sector.
    fn flat(&self, x: DVec3) -> DVec2 {
        DVec2::new(x.dot(self.axes[0]), x.dot(self.axes[1]))
    }
    /// Whether `p` lies inside one of the faces. A point on a flat edge between two of them
    /// lies inside one: the crossing rule counts that side for one face only.
    fn inside(&self, p: DVec2) -> bool {
        self.faces.iter().any(|&(start, count)| {
            let mut inside = false;
            for k in 0..count {
                let (a, b) = (self.points[start + k], self.points[start + (k + 1) % count]);
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y)
                {
                    inside = !inside;
                }
            }
            inside
        })
    }
    /// Whether `p` lies inside the sector, at least `gap` from each of its sides but those from
    /// the vertex to `skip`: else the corner, other than the vertex, nearest to where it fails.
    fn clear(&self, p: DVec2, gap: f64, skip: &[Id]) -> Result<(), Id> {
        let vertex = self.vertex;
        let skipped = |i: usize, j: usize| {
            (self.ids[i] == vertex && skip.contains(&self.ids[j]))
                || (self.ids[j] == vertex && skip.contains(&self.ids[i]))
        };
        let nearest = |of: &[usize]| {
            of.iter()
                .copied()
                .filter(|&k| self.ids[k] != vertex)
                .min_by(|&a, &b| {
                    p.distance(self.points[a])
                        .total_cmp(&p.distance(self.points[b]))
                })
                .map_or(vertex, |k| self.ids[k])
        };
        if !self.inside(p) {
            let all: Vec<usize> = (0..self.points.len()).collect();
            return Err(nearest(&all));
        }
        let close = self
            .sides
            .iter()
            .filter(|&&(i, j)| !skipped(i, j))
            .map(|&(i, j)| (distance(p, self.points[i], self.points[j]), i, j))
            .filter(|&(d, _, _)| d < gap)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match close {
            Some((_, i, j)) => Err(nearest(&[i, j])),
            None => Ok(()),
        }
    }
    /// How many times `direction` fits from the vertex into the sector before it meets a side,
    /// when it points into its corner.
    fn room(&self, direction: DVec2) -> Option<f64> {
        let turn = |from: DVec2, to: DVec2| {
            let angle = from.perp_dot(to).atan2(from.dot(to));
            if angle < 0. { angle + TAU } else { angle }
        };
        let at = turn(self.next, direction);
        if !(at > 0. && at < turn(self.next, self.previous)) {
            return None;
        }
        let vertex = self.vertex;
        self.sides
            .iter()
            .filter(|&&(i, j)| self.ids[i] != vertex && self.ids[j] != vertex)
            .filter_map(|&(i, j)| {
                let (a, b) = (self.points[i], self.points[j]);
                let along = b - a;
                let across = direction.perp_dot(along);
                if across.abs() < 1e-300 {
                    return None;
                }
                let t = a.perp_dot(along) / across;
                let u = a.perp_dot(direction) / across;
                (t > 0. && (0. ..=1.).contains(&u)).then_some(t)
            })
            .min_by(f64::total_cmp)
    }
}

/// From `p` to the segment from `a` to `b`.
fn distance(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.length_squared().max(1e-300)).clamp(0., 1.);
    p.distance(a + along * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Primitive;
    use crate::geometry::{
        curve::{self, Curve, Fill, Plate, Point, Shape as Built, Side as Thickness},
        cuts, inset, operations,
        primitives::{self, Parameters},
    };
    use glam::{Mat4, Vec2, Vec3};

    // The outlines of mapas/estudio/arredondar/casos.md.
    const SMOOTH_C: [(f32, f32, bool); 12] = [
        (0.37, 0.82, true),
        (0.55, 0.80, false),
        (0.65, 0.62, false),
        (0.65, 0.40, false),
        (0.55, 0.22, false),
        (0.37, 0.20, true),
        (0.37, 0.32, true),
        (0.50, 0.34, false),
        (0.54, 0.45, false),
        (0.54, 0.57, false),
        (0.50, 0.68, false),
        (0.37, 0.70, true),
    ];
    const POLY_C: [(f32, f32); 18] = [
        (0.37, 0.82),
        (0.48, 0.82),
        (0.565, 0.778),
        (0.627, 0.665),
        (0.65, 0.51),
        (0.627, 0.355),
        (0.565, 0.242),
        (0.48, 0.2),
        (0.37, 0.2),
        (0.37, 0.32),
        (0.46, 0.32),
        (0.5, 0.3455),
        (0.529, 0.415),
        (0.54, 0.51),
        (0.529, 0.605),
        (0.5, 0.6745),
        (0.46, 0.7),
        (0.37, 0.7),
    ];
    const L_PLATE: [(f32, f32); 6] = [
        (0., 0.),
        (0.6, 0.),
        (0.6, 0.2),
        (0.2, 0.2),
        (0.2, 0.6),
        (0., 0.6),
    ];
    const CHAMFERED: [(f32, f32); 5] = [(0., 0.), (1., 0.), (1., 0.9), (0.9, 1.), (0., 1.)];

    fn plate(points: &[(f32, f32, bool)], segments: u32, thickness: f32) -> EditableMesh {
        let curve = Curve {
            points: points
                .iter()
                .map(|&(x, y, corner)| Point {
                    at: Vec2::new(x, y),
                    corner,
                })
                .collect(),
            closed: true,
            segments,
            mirror: None,
        };
        let shape = Built::Plate(Plate {
            thickness,
            side: Thickness::Center,
            smooth_walls: true,
            fill: Fill::Single,
        });
        curve::build(&curve, &shape, Mat4::IDENTITY).unwrap().mesh
    }
    fn corners(points: &[(f32, f32)]) -> Vec<(f32, f32, bool)> {
        points.iter().map(|&(x, y)| (x, y, true)).collect()
    }
    fn at(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }
    fn edges_where(mesh: &EditableMesh, rule: impl Fn(Vec3, Vec3) -> bool) -> Vec<Id> {
        mesh.data()
            .edges
            .iter()
            .filter(|e| {
                rule(
                    mesh.position(e.vertices[0]).unwrap(),
                    mesh.position(e.vertices[1]).unwrap(),
                )
            })
            .map(|e| e.id)
            .collect()
    }
    fn edge_at(mesh: &EditableMesh, a: Vec3, b: Vec3) -> Id {
        let near = |p: Vec3, q: Vec3| p.distance(q) < 1e-4;
        let found = edges_where(mesh, |p, q| {
            (near(p, a) && near(q, b)) || (near(p, b) && near(q, a))
        });
        assert_eq!(found.len(), 1, "one edge between {a} and {b}");
        found[0]
    }
    fn vertex_at(mesh: &EditableMesh, p: Vec3) -> Id {
        let found: Vec<Id> = mesh
            .data()
            .vertices
            .iter()
            .filter(|v| Vec3::from(v.position).distance(p) < 1e-4)
            .map(|v| v.id)
            .collect();
        assert_eq!(found.len(), 1, "one vertex at {p}");
        found[0]
    }
    fn front(thickness: f32) -> impl Fn(Vec3, Vec3) -> bool + Copy {
        move |a, b| (a.z - thickness / 2.).abs() < 1e-5 && (b.z - thickness / 2.).abs() < 1e-5
    }
    fn r_c(p: Vec3) -> f32 {
        Vec2::new(p.x - 0.37, p.y - 0.51).length()
    }
    fn cube() -> EditableMesh {
        primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap()
    }
    fn cylinder(sides: u32) -> EditableMesh {
        primitives::generate(Primitive::Cylinder, sides, Parameters::default()).unwrap()
    }
    fn rim(cylinder: &EditableMesh) -> Vec<Id> {
        edges_where(cylinder, |a, b| {
            (a.y - 0.5).abs() < 1e-5
                && (b.y - 0.5).abs() < 1e-5
                && Vec2::new(a.x, a.z).length() > 0.499
                && Vec2::new(b.x, b.z).length() > 0.499
        })
    }
    /// The bevel's tolerance: 1e-5 of the diagonal of the box around the piece.
    fn tolerance(mesh: &EditableMesh) -> f64 {
        let (min, max) = mesh.prepared().bounds.unwrap();
        f64::from((max - min).length().max(1e-5) * 1e-5)
    }
    fn gap(mesh: &EditableMesh) -> f64 {
        10. * tolerance(mesh)
    }
    fn analysis(mesh: &EditableMesh, ids: &[Id], segments: u32) -> Analysis {
        let selection = Selection {
            mode: Mode::Edge,
            ids: ids.to_vec(),
            through: false,
        };
        Analysis::new(mesh, &selection, segments)
            .unwrap_or_else(|r| panic!("{} edges: {}", ids.len(), r.message))
    }
    fn planned(mesh: &EditableMesh, ids: &[Id], width: f64, segments: u32) -> (Analysis, Plan) {
        let analysis = analysis(mesh, ids, segments);
        let plan = analysis.at(mesh, width, tolerance(mesh));
        (analysis, plan)
    }
    /// The strips round `ids` at `width` with nothing in the way, adding `added` (vertices,
    /// faces): the plan.
    fn strips(
        mesh: &EditableMesh,
        ids: &[Id],
        width: f64,
        segments: u32,
        added: (isize, isize),
    ) -> Plan {
        let (analysis, plan) = planned(mesh, ids, width, segments);
        assert_eq!(analysis.route, Route::Strips, "{} edges", ids.len());
        assert!(
            plan.limits.is_empty(),
            "{} edges at {width}/{segments}: {:?}",
            ids.len(),
            plan.limits
        );
        assert_eq!(
            analysis.counts(&plan),
            added,
            "{} edges at {width}/{segments}",
            ids.len()
        );
        plan
    }
    fn kind(mesh: &EditableMesh, plan: &Plan, p: Vec3) -> Kind {
        let v = vertex_at(mesh, p);
        plan.ends
            .iter()
            .find(|e| e.vertex == v)
            .unwrap_or_else(|| panic!("an end at {p}"))
            .kind
    }
    fn end(mesh: &EditableMesh, plan: &Plan, p: Vec3) -> End {
        let v = vertex_at(mesh, p);
        plan.ends.iter().find(|e| e.vertex == v).unwrap().clone()
    }
    /// The legs of `end` at `width`, where they are.
    fn legs(end: &End, width: f64) -> Vec<DVec3> {
        end.legs
            .iter()
            .map(|l| end.position + l.at * width)
            .collect()
    }
    fn has(points: &[DVec3], p: Vec3) -> bool {
        points.iter().any(|q| q.distance(p.as_dvec3()) < 1e-6)
    }
    const CONCAVE: Kind = Kind::Join { concave: true };
    const CONVEX: Kind = Kind::Join { concave: false };

    #[test]
    fn offset_lines_meet_on_the_bisector() {
        // The first side along +x with the face to its left; the second at φ from it, turning
        // into the face, which lies between the two.
        for degrees in [30., 90., 180., 270., 359.] {
            let phi = f64::to_radians(degrees);
            let first = DVec3::Y;
            let second = DVec3::new(phi.sin(), -phi.cos(), 0.);
            let q = meet([first, second]).unwrap();
            assert!((q.dot(first) - 1.).abs() < 1e-9, "{degrees}: {q}");
            assert!((q.dot(second) - 1.).abs() < 1e-9, "{degrees}: {q}");
            let expected = 1. / (phi / 2.).sin();
            assert!(
                (q.length() - expected).abs() < 1e-9 * expected,
                "{degrees}: {}",
                q.length()
            );
            let bisector = DVec3::new((phi / 2.).cos(), (phi / 2.).sin(), 0.);
            assert!(q.normalize().distance(bisector) < 1e-9, "{degrees}: {q}");
        }
        // Back over itself, the two lines never meet.
        assert!(meet([DVec3::Y, -DVec3::Y]).is_none());
    }

    #[test]
    fn a_slide_ends_one_width_from_the_edge() {
        for degrees in [2., 30., 45., 90., 135., 178.] {
            let theta = f64::to_radians(degrees);
            let length = slide(theta);
            // Along a side at θ from the rounded edge, the leg is one width from its line.
            let leg = DVec3::new(theta.cos(), theta.sin(), 0.) * length;
            assert!((leg.y - 1.).abs() < 1e-12, "{degrees}: {leg}");
        }
        // C9a: the top edge slides w·√2 along the short edge at 45°, which ends the cap's leg
        // on it, w/0.1 of the way along.
        let plate = plate(&corners(&CHAMFERED), 1, 0.2);
        let top = edge_at(&plate, at(0.9, 1., 0.1), at(0., 1., 0.1));
        let short = edge_at(&plate, at(1., 0.9, 0.1), at(0.9, 1., 0.1));
        let plan = strips(&plate, &[top], 0.05, 2, (4, 2));
        let tip = end(&plate, &plan, at(0.9, 1., 0.1));
        assert_eq!(tip.kind, Kind::Slide);
        let index = plate.prepared().edges[&short];
        let (_, length) = tip
            .legs
            .iter()
            .find_map(|l| l.on.filter(|(e, _)| *e == index))
            .unwrap();
        assert!((length - std::f64::consts::SQRT_2).abs() < 1e-6, "{length}");
        assert!(has(&legs(&tip, 0.05), at(0.95, 0.95, 0.1)));
    }

    #[test]
    fn the_profile_is_the_clips_circle() {
        let cube = cube();
        let edge = edge_at(&cube, at(0.5, 0.5, 0.5), at(0.5, 0.5, -0.5));
        for segments in [1, 2, 4] {
            let analysis = analysis(&cube, &[edge], segments);
            let frame = &analysis.frames[0];
            assert_eq!(frame.profile.len(), segments as usize + 1);
            // At unit width a square edge rounds with radius 1, about the point one unit into
            // both faces.
            let center = frame.inward[0] + frame.inward[1];
            for c in &frame.profile {
                assert!((c.distance(center) - 1.).abs() < 1e-12, "{c}");
                assert!(c.dot(frame.direction).abs() < 1e-12);
            }
            assert!((frame.middle.distance(center) - 1.).abs() < 1e-12);
            // The inward directions are the ends of the circle the formula gives.
            let at_end = |theta: f64| {
                let radius = 1. / (frame.angle * 0.5).tan();
                let dot = frame.normals[0].dot(frame.normals[1]);
                let tangent = (frame.normals[1] - frame.normals[0] * dot).normalize();
                -(frame.normals[0] + frame.normals[1]) * radius / (1. + dot)
                    + (frame.normals[0] * theta.cos() + tangent * theta.sin()) * radius
            };
            assert!(at_end(0.).distance(frame.inward[0]) < 1e-12);
            assert!(at_end(frame.angle).distance(frame.inward[1]) < 1e-12);
        }
    }

    #[test]
    fn cube_edges_slide_weld_or_go_to_the_cuts() {
        let cube = cube();
        let top = |a: Vec3, b: Vec3| a.y == 0.5 && b.y == 0.5;
        let one = edge_at(&cube, at(0.5, 0.5, 0.5), at(0.5, 0.5, -0.5));
        for s in [1, 4] {
            let plan = strips(&cube, &[one], 0.15, s, (2 * s as isize, s as isize));
            assert!(plan.ends.iter().all(|e| e.kind == Kind::Slide));
        }
        // R2: an edge of the cube rounds at 0.5, its legs sliding half the neighbours; at 1 a
        // leg reaches the far corner.
        strips(&cube, &[one], 0.5, 2, (4, 2));
        let (_, plan) = planned(&cube, &[one], 1., 2);
        let limit = &plan.limits[0];
        assert_eq!((limit.kind, limit.component), (LimitKind::Reach, one));
        assert!((limit.fits.unwrap() - (1. - gap(&cube))).abs() < 1e-9);
        // Two edges of a corner weld; three are a knot, and vertices go to the cuts.
        let pair = [
            edge_at(&cube, at(0.5, 0.5, 0.5), at(0.5, 0.5, -0.5)),
            edge_at(&cube, at(0.5, 0.5, 0.5), at(-0.5, 0.5, 0.5)),
        ];
        let plan = strips(&cube, &pair, 0.1, 3, (9, 6));
        assert_eq!(kind(&cube, &plan, at(0.5, 0.5, 0.5)), CONVEX);
        let joined = end(&cube, &plan, at(0.5, 0.5, 0.5));
        assert!(has(&legs(&joined, 0.1), at(0.4, 0.5, 0.4)));
        assert!(has(&legs(&joined, 0.1), at(0.5, 0.4, 0.5)));
        let corner = vertex_at(&cube, at(0.5, 0.5, 0.5));
        let three = edges_where(&cube, |a, b| {
            let c = at(0.5, 0.5, 0.5);
            a.distance(c) < 1e-5 || b.distance(c) < 1e-5
        });
        assert_eq!(
            analysis(&cube, &three, 3).route,
            Route::Cuts(Cause::Knot(corner))
        );
        let selection = Selection {
            mode: Mode::Vertex,
            ids: vec![corner],
            through: false,
        };
        let vertices = Analysis::new(&cube, &selection, 2).unwrap();
        assert_eq!(vertices.route, Route::Cuts(Cause::Vertices));
        // R3 for the strips: two opposite edges of the top meet on its sides at 0.5.
        let opposite = [
            edge_at(&cube, at(0.5, 0.5, 0.5), at(0.5, 0.5, -0.5)),
            edge_at(&cube, at(-0.5, 0.5, 0.5), at(-0.5, 0.5, -0.5)),
        ];
        let (_, plan) = planned(&cube, &opposite, 0.5, 1);
        let limit = &plan.limits[0];
        assert_eq!(limit.kind, LimitKind::Overlap);
        assert!(opposite.contains(&limit.component));
        assert_eq!(limit.others.len(), 1);
        assert!(opposite.contains(&limit.others[0]) && limit.others[0] != limit.component);
        let fits = limit.fits.unwrap();
        assert!((fits - (1. - gap(&cube)) / 2.).abs() < 1e-9, "{fits}");
        strips(&cube, &opposite, 0.4999, 1, (4, 2));
        // The whole top, a loop of four joins.
        let all = edges_where(&cube, top);
        strips(&cube, &all, 0.1, 2, (8, 8));
    }

    #[test]
    fn plates_step_where_the_outline_turns_in() {
        let l = plate(&corners(&L_PLATE), 1, 0.1);
        // C3: T on (0.6; 0.2), P in the concave corner on the plane x = 0.2.
        let arm = edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05));
        for (width, s, added) in [(0.02, 1, (3, 2)), (0.02, 3, (7, 4)), (0.001, 1, (3, 2))] {
            let plan = strips(&l, &[arm], width, s, added);
            assert_eq!(kind(&l, &plan, at(0.6, 0.2, 0.05)), Kind::Slide);
            let step = end(&l, &plan, at(0.2, 0.2, 0.05));
            assert_eq!(step.kind, Kind::Step);
            assert_eq!(step.why, Some(StepWhy::TurnsIn));
            assert!((step.normal.x.abs() - 1.).abs() < 1e-12, "{}", step.normal);
            let w = width as f32;
            let points = legs(&step, width);
            assert!(has(&points, at(0.2, 0.2 - w, 0.05)), "{points:?}");
            assert!(has(&points, at(0.2, 0.2, 0.05 - w)), "{points:?}");
            assert!(step.sections[0].iter().all(|c| c.x.abs() < 1e-12));
        }
        // C4: the two inner arms weld on x = y.
        let arms = [arm, edge_at(&l, at(0.2, 0.2, 0.05), at(0.2, 0.6, 0.05))];
        for (width, s, added) in [(0.02, 1, (3, 2)), (0.02, 3, (9, 6)), (0.001, 1, (3, 2))] {
            let plan = strips(&l, &arms, width, s, added);
            let joined = end(&l, &plan, at(0.2, 0.2, 0.05));
            assert_eq!(joined.kind, CONCAVE);
            let w = width as f32;
            let points = legs(&joined, width);
            assert!(has(&points, at(0.2 - w, 0.2 - w, 0.05)), "{points:?}");
            assert!(has(&points, at(0.2, 0.2, 0.05 - w)), "{points:?}");
            for c in &joined.sections[0] {
                assert!((c.x - c.y).abs() < 1e-9, "{c}");
            }
            assert!(
                joined.sections[1]
                    .iter()
                    .all(|p| joined.sections[0].contains(p))
            );
        }
        // C4b: the whole front, a loop; C4r: the outer edge, T T.
        strips(&l, &edges_where(&l, front(0.1)), 0.02, 2, (12, 12));
        let outer = edge_at(&l, at(0., 0., 0.05), at(0.6, 0., 0.05));
        strips(&l, &[outer], 0.02, 3, (6, 3));
        // C4c: the concave upright is the clip's to refuse.
        let upright = edge_at(&l, at(0.2, 0.2, 0.05), at(0.2, 0.2, -0.05));
        assert_eq!(
            analysis(&l, &[upright], 2).route,
            Route::Cuts(Cause::Edge(upright))
        );

        let handle = plate(&corners(&POLY_C), 3, 0.1);
        let outer = edges_where(&handle, |a, b| {
            front(0.1)(a, b) && r_c(a) > 0.24 && r_c(b) > 0.24
        });
        let inner = edges_where(&handle, |a, b| {
            front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
        });
        let all = edges_where(&handle, front(0.1));
        assert_eq!((outer.len(), inner.len(), all.len()), (8, 8, 18));
        for (width, s) in [(0.02, 2), (0.01, 1), (0.002, 1)] {
            let n = s as isize;
            // C2a, C2b, C2c.
            let plan = strips(&handle, &outer, width, s, (9 * n, 8 * n));
            assert!(
                plan.ends
                    .iter()
                    .all(|e| matches!(e.kind, Kind::Slide | Kind::Join { concave: false }))
            );
            let plan = strips(&handle, &inner, width, s, (9 * n, 8 * n));
            assert_eq!(kind(&handle, &plan, at(0.37, 0.32, 0.05)), Kind::Slide);
            assert_eq!(kind(&handle, &plan, at(0.37, 0.7, 0.05)), Kind::Slide);
            assert_eq!(kind(&handle, &plan, at(0.5, 0.3455, 0.05)), CONCAVE);
            strips(&handle, &all, width, s, (18 * n, 18 * n));
        }
        // C2d: the first N inner edges from the bottom tip, T then P on the concave corner.
        let mut chain = inner.clone();
        let top = |id: &Id| {
            let e = handle.edge(*id).unwrap();
            e.vertices
                .map(|v| handle.position(v).unwrap().y)
                .into_iter()
                .fold(f32::MIN, f32::max)
        };
        chain.sort_by(|a, b| top(a).total_cmp(&top(b)));
        for n in 1..=4isize {
            let plan = strips(&handle, &chain[..n as usize], 0.01, 1, (n + 2, n + 1));
            assert_eq!(plan.ends.iter().filter(|e| e.kind == Kind::Step).count(), 1);
        }
        // C2e: an inner edge with two concave ends, P P.
        let both = edge_at(&handle, at(0.529, 0.415, 0.05), at(0.54, 0.51, 0.05));
        for (width, s, added) in [(0.01, 1, (4, 3)), (0.002, 2, (6, 4))] {
            let plan = strips(&handle, &[both], width, s, added);
            assert!(plan.ends.iter().all(|e| e.why == Some(StepWhy::TurnsIn)));
        }
    }

    #[test]
    fn the_mugs_handle_slides_steps_and_welds() {
        let tip = at(0.37, 0.2, 0.05);
        // C1d: from the bottom tip to the next sample of the outer arc.
        let lone = |handle: &EditableMesh| {
            let one = edges_where(handle, |a, b| {
                front(0.1)(a, b)
                    && ((a.distance(tip) < 1e-4 && r_c(b) > 0.24)
                        || (b.distance(tip) < 1e-4 && r_c(a) > 0.24))
            });
            assert_eq!(one.len(), 1);
            one[0]
        };
        let away = |handle: &EditableMesh, edge: Id| {
            let e = handle.edge(edge).unwrap();
            e.vertices
                .map(|v| handle.position(v).unwrap())
                .into_iter()
                .find(|p| p.distance(tip) > 1e-4)
                .unwrap()
        };
        // With 2 segments a span the far end turns +11.5°: T while 5.0·w fits on the next edge
        // (0.09 long), P past it.
        let handle = plate(&SMOOTH_C, 2, 0.1);
        let one = lone(&handle);
        let other = away(&handle, one);
        for width in [0.018, 0.005] {
            let plan = strips(&handle, &[one], width, 1, (2, 1));
            assert!(plan.ends.iter().all(|e| e.kind == Kind::Slide));
        }
        let plan = strips(&handle, &[one], 0.02, 1, (3, 2));
        assert_eq!(kind(&handle, &plan, tip), Kind::Slide);
        let step = end(&handle, &plan, other);
        assert!(
            matches!(step.why, Some(StepWhy::SlideTooLong(_))),
            "{:?}",
            step.why
        );
        // With 3 it turns −0.463° there and steps at any width.
        let handle = plate(&SMOOTH_C, 3, 0.1);
        let one = lone(&handle);
        let other = away(&handle, one);
        for width in [0.02, 0.018, 0.005] {
            let plan = strips(&handle, &[one], width, 1, (3, 2));
            assert_eq!(kind(&handle, &plan, tip), Kind::Slide);
            assert_eq!(
                end(&handle, &plan, other).why,
                Some(StepWhy::NearlyStraight)
            );
        }
        // C1e: the middle edge of the outer arc, turns of 9.14° on both sides.
        let middle = edges_where(&handle, |a, b| {
            front(0.1)(a, b)
                && r_c(a) > 0.24
                && r_c(b) > 0.24
                && a.x > 0.645
                && b.x > 0.645
                && (a.y - 0.51) * (b.y - 0.51) <= 0.
        });
        assert_eq!(middle.len(), 1);
        let plan = strips(&handle, &middle, 0.02, 2, (6, 4));
        assert!(plan.ends.iter().all(|e| e.kind == Kind::Step));
        for width in [0.005, 0.001, 0.0002] {
            strips(&handle, &middle, width, 2, (4, 2));
        }
        for segments_a_span in [3, 2] {
            let handle = plate(&SMOOTH_C, segments_a_span, 0.1);
            let cap = edges_where(&handle, front(0.1));
            let k = cap.len() as isize;
            assert_eq!(k, if segments_a_span == 3 { 32 } else { 22 });
            // C1a: the cap loop at any width.
            for (width, s) in [(0.01, 1), (0.01, 3), (0.02, 2), (0.002, 1), (0.0005, 1)] {
                let n = s as isize;
                let plan = strips(&handle, &cap, width, s, (k * n, k * n));
                assert!(
                    plan.ends
                        .iter()
                        .all(|e| matches!(e.kind, Kind::Join { .. }))
                );
            }
            // C1a′: both caps.
            let both = edges_where(&handle, |a, b| front(0.1)(a, b) || front(0.1)(-a, -b));
            strips(&handle, &both, 0.01, 2, (4 * k, 4 * k));
            // C1b and C1c: the arcs, T on the tips and joins between.
            let outer = edges_where(&handle, |a, b| {
                front(0.1)(a, b) && r_c(a) > 0.24 && r_c(b) > 0.24
            });
            let inner = edges_where(&handle, |a, b| {
                front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
            });
            assert_eq!(outer.len(), inner.len());
            let n = outer.len() as isize;
            for (width, s) in [(0.01, 1), (0.01, 3), (0.002, 1), (0.0005, 1), (0.02, 2)] {
                let m = s as isize;
                for arc in [&outer, &inner] {
                    let plan = strips(&handle, arc, width, s, ((n + 1) * m, n * m));
                    let slides = plan.ends.iter().filter(|e| e.kind == Kind::Slide).count();
                    assert_eq!(slides, 2);
                }
            }
            let plan = strips(&handle, &outer, 0.01, 1, (n + 1, n));
            let concave = plan.ends.iter().filter(|e| e.kind == CONCAVE).count();
            assert_eq!(concave, if segments_a_span == 3 { 2 } else { 0 });
        }
    }

    #[test]
    fn nearly_flat_and_short_neighbours() {
        let nearly_flat = |convex: bool| {
            let sign = if convex { 1. } else { -1. };
            let d = sign * 0.5 * 0.2f32.to_radians().tan();
            let points = [(0., 0.), (1., 0.), (1., 1.), (0.5, 1. + d), (0., 1.)];
            (plate(&corners(&points), 1, 0.2), d)
        };
        for convex in [true, false] {
            let (square, d) = nearly_flat(convex);
            let middle = at(0.5, 1. + d, 0.1);
            // C8a and C8c: T on (1; 1), P on the 0.4° turn.
            let edge = edge_at(&square, at(1., 1., 0.1), middle);
            for width in [0.02, 0.0035, 0.003] {
                let plan = strips(&square, &[edge], width, 2, (5, 3));
                assert_eq!(kind(&square, &plan, at(1., 1., 0.1)), Kind::Slide);
                let step = end(&square, &plan, middle);
                assert_eq!(step.why, Some(StepWhy::NearlyStraight), "{convex}");
            }
            // C8b and C8d: both halves weld on the turn.
            let halves = [edge, edge_at(&square, middle, at(0., 1., 0.1))];
            let plan = strips(&square, &halves, 0.02, 2, (6, 4));
            assert_eq!(
                kind(&square, &plan, middle),
                Kind::Join { concave: !convex }
            );
            // C8e: the upright of the turn, convex or the clip's to refuse.
            let upright = edge_at(&square, middle, at(0.5, 1. + d, -0.1));
            let analysis = analysis(&square, &[upright], 2);
            if convex {
                assert_eq!(analysis.route, Route::Strips);
            } else {
                assert_eq!(analysis.route, Route::Cuts(Cause::Edge(upright)));
            }
        }

        let plate = plate(&corners(&CHAMFERED), 1, 0.2);
        let corner = at(0.9, 1., 0.1);
        let top = edge_at(&plate, corner, at(0., 1., 0.1));
        let short = edge_at(&plate, at(1., 0.9, 0.1), corner);
        // C9a: T while w·√2 fits on the short edge, P past it with the cap's leg at (0.9; 1 − w).
        for width in [0.05, 0.063, 0.064, 0.07, 0.09, 0.095] {
            let plan = strips(&plate, &[top], width, 2, (4, 2));
            assert_eq!(kind(&plate, &plan, corner), Kind::Slide);
        }
        for width in [0.101, 0.12] {
            let plan = strips(&plate, &[top], width, 2, (5, 3));
            let step = end(&plate, &plan, corner);
            assert_eq!(step.why, Some(StepWhy::SlideTooLong(short)));
            assert!(has(&legs(&step, width), at(0.9, 1. - width as f32, 0.1)));
        }
        // C9b: the top and the right edge slide onto the short edge from its two ends while
        // the slides fit side by side; past that both ends step and it stays whole.
        let pair = [top, edge_at(&plate, at(1., 0.9, 0.1), at(1., 0., 0.1))];
        for width in [0.03, 0.04] {
            let plan = strips(&plate, &pair, width, 2, (8, 4));
            assert!(plan.ends.iter().all(|e| e.kind == Kind::Slide));
        }
        for width in [0.05, 0.063, 0.07] {
            let plan = strips(&plate, &pair, width, 2, (10, 6));
            assert_eq!(kind(&plate, &plan, corner), Kind::Step);
            assert_eq!(kind(&plate, &plan, at(1., 0.9, 0.1)), Kind::Step);
            assert!(plan.ends.iter().flat_map(|e| &e.legs).all(|l| {
                l.on.is_none_or(|(e, _)| e != plate.prepared().edges[&short])
            }));
        }
        // The top at 0.25 is wider than the walls (0.2): the wall's leg reaches the bottom.
        let (_, plan) = planned(&plate, &[top], 0.25, 2);
        let limit = &plan.limits[0];
        assert_eq!((limit.kind, limit.component), (LimitKind::Reach, top));
        let bottoms = [at(0.9, 1., -0.1), at(0., 1., -0.1)].map(|p| vertex_at(&plate, p));
        assert!(bottoms.contains(&limit.reached.unwrap()));
        assert!((limit.fits.unwrap() - (0.2 - gap(&plate))).abs() < 1e-6);
    }

    #[test]
    fn cylinder_rims_round_whole_or_one_edge_at_a_time() {
        for sides in [32u32, 128, 256] {
            let cylinder = cylinder(sides);
            let rim = rim(&cylinder);
            assert_eq!(rim.len(), sides as usize);
            let n = sides as isize;
            // C6a: the whole rim, a loop of convex joins.
            for s in [1, 3] {
                let plan = strips(&cylinder, &rim, 0.05, s, (n * s as isize, n * s as isize));
                assert!(plan.ends.iter().all(|e| e.kind == CONVEX));
            }
        }
        // C6b: one edge. With 32 sides at 0.002 both ends slide (5.13·w < 0.098); at 0.05, and
        // with 128 (the cap beyond runs at 2.81° from the edge) and 256 sides (1.41° < 2°) at
        // 0.002, both step.
        for (sides, width, added, kind) in [
            (32u32, 0.002, (4, 2), Kind::Slide),
            (32, 0.05, (6, 4), Kind::Step),
            (128, 0.002, (6, 4), Kind::Step),
            (256, 0.002, (6, 4), Kind::Step),
        ] {
            let cylinder = cylinder(sides);
            let plan = strips(&cylinder, &rim(&cylinder)[..1], width, 2, added);
            assert!(
                plan.ends.iter().all(|e| e.kind == kind),
                "{sides} at {width}"
            );
        }
    }

    #[test]
    fn sectors_and_floors_round_by_strips() {
        // G5: the upright of a tube ends among the quads of its caps. With an even count of
        // segments the middle of the arc lies on the radial edge between them, which ends
        // there; with an odd one the arc crosses it, one new point at each end.
        let tube = primitives::generate(Primitive::Tube, 8, Parameters::default()).unwrap();
        let upright = edges_where(&tube, |a, b| {
            (a.y - b.y).abs() > 0.9 && a.x.hypot(a.z) > 0.49
        })[0];
        for (s, added, crossings) in [(4, (8, 4), 0), (3, (8, 3), 1), (1, (4, 1), 1)] {
            let plan = strips(&tube, &[upright], 0.02, s, added);
            for end in &plan.ends {
                assert_eq!(end.kind, Kind::Slide);
                assert_eq!(end.crossings.len(), crossings, "{s}");
                assert_eq!(end.passing.len(), 1, "{s}");
            }
        }
        // The rim inside the top cap: the cap beside it turns in past the radial edge, which
        // lies behind both steps and does not change.
        let r = 0.375 * std::f32::consts::FRAC_1_SQRT_2;
        let rim = edge_at(&tube, at(0., 0.5, 0.375), at(r, 0.5, r));
        for s in [1, 3] {
            let n = s as isize;
            let plan = strips(&tube, &[rim], 0.02, s, (2 * n + 2, n + 2));
            assert!(plan.ends.iter().all(|e| e.why == Some(StepWhy::TurnsIn)));
            assert!(plan.ends.iter().all(|e| e.passing.is_empty()));
        }
        // The tip of a pyramid has more sectors around it than an end is built for.
        let pyramid = primitives::generate(Primitive::Pyramid, 8, Parameters::default()).unwrap();
        let (_, top) = pyramid.prepared().bounds.unwrap();
        let side = edges_where(&pyramid, |a, b| (a.y.max(b.y) - top.y).abs() < 1e-5)[0];
        assert!(matches!(
            analysis(&pyramid, &[side], 2).route,
            Route::Cuts(Cause::Unbuilt(_))
        ));
        // G7: a block risen from the middle of the top of a cube, whose uprights end on the
        // floor around it; its top is a loop of joins (C7).
        let cube = cube();
        let top = cube
            .data()
            .faces
            .iter()
            .find(|f| {
                f.corners
                    .iter()
                    .all(|c| cube.position(c.vertex).unwrap().y == 0.5)
            })
            .unwrap()
            .id;
        let block = inset::apply(
            &cube,
            &Selection {
                mode: Mode::Face,
                ids: vec![top],
                through: false,
            },
            50.,
            Vec3::new(0., 0.25, 0.),
            false,
        )
        .unwrap()
        .mesh;
        let uprights = edges_where(&block, |a, b| {
            let (low, high) = (a.y.min(b.y), a.y.max(b.y));
            (low - 0.5).abs() < 1e-5 && (high - 0.75).abs() < 1e-5
        });
        assert_eq!(uprights.len(), 4);
        // T on the top, and a floor at the foot, whose flat diagonal lies outside the arc.
        for s in [1, 2, 4] {
            let n = s as isize;
            let plan = strips(&block, &uprights[..1], 0.05, s, (2 * n + 1, n + 1));
            let foot = plan.ends.iter().find(|e| e.position.y < 0.6).unwrap();
            assert_eq!(foot.kind, Kind::Floor);
            assert!(foot.normal.y > 0.999 && foot.passing.is_empty());
            assert_eq!(foot.inserted.len(), 2);
            let top = plan.ends.iter().find(|e| e.position.y > 0.6).unwrap();
            assert_eq!(top.kind, Kind::Slide);
            // The floor is no end only the strips round.
            assert_eq!(plan.strips_only, None);
        }
        let rim = edges_where(&block, |a, b| {
            (a.y - 0.75).abs() < 1e-5 && (b.y - 0.75).abs() < 1e-5
        });
        assert_eq!(rim.len(), 4);
        let plan = strips(&block, &rim, 0.05, 3, (12, 12));
        assert!(plan.ends.iter().all(|e| e.kind == CONVEX));
        // G9: a floor of squares cut by loops.
        let mut floor = cube.clone();
        for axis in [0, 2] {
            let across = edges_where(&floor, |a, b| {
                a.y == 0.5 && b.y == 0.5 && (a[axis] - b[axis]).abs() > 0.9
            })[0];
            floor = cuts::loop_cut(&floor, across, 2, 0.).unwrap().output.mesh;
        }
        let middle = floor
            .data()
            .faces
            .iter()
            .find(|f| {
                f.corners.iter().all(|c| {
                    let p = floor.position(c.vertex).unwrap();
                    p.y == 0.5 && p.x.abs() < 0.2 && p.z.abs() < 0.2
                })
            })
            .unwrap()
            .id;
        let floor = operations::extrude(
            &floor,
            &Selection {
                mode: Mode::Face,
                ids: vec![middle],
                through: false,
            },
            Vec3::new(0., 0.25, 0.),
            false,
        )
        .unwrap()
        .mesh;
        let uprights = edges_where(&floor, |a, b| {
            let (low, high) = (a.y.min(b.y), a.y.max(b.y));
            (low - 0.5).abs() < 1e-5 && (high - 0.75).abs() < 1e-5 && a.x.abs() < 0.3
        });
        assert_eq!(uprights.len(), 4);
        // The floor around each foot is three squares, the grid's edges outside the arc.
        for s in [1, 2, 4] {
            let n = s as isize;
            let plan = strips(&floor, &uprights, 0.05, s, (4 * (2 * n + 1), 4 * (n + 1)));
            let floors = plan.ends.iter().filter(|e| e.kind == Kind::Floor).count();
            assert_eq!(floors, 4);
        }
    }

    #[test]
    fn an_edge_a_loop_cut_split_welds_in_line() {
        // Both halves of the top front edge of the cube, which a loop cut split: two sectors
        // around the cut, each with a face of both halves. They weld square to the edge, and
        // each leg lies on the loop's edge in its sector, which ends there.
        let cube = cube();
        let edge = edge_at(&cube, at(-0.5, 0.5, 0.5), at(0.5, 0.5, 0.5));
        let cut = cuts::loop_cut(&cube, edge, 1, 0.).unwrap().output.mesh;
        let halves = [
            edge_at(&cut, at(-0.5, 0.5, 0.5), at(0., 0.5, 0.5)),
            edge_at(&cut, at(0., 0.5, 0.5), at(0.5, 0.5, 0.5)),
        ];
        for s in [1, 2, 4] {
            let n = s as isize;
            let plan = strips(&cut, &halves, 0.1, s, (3 * n, 2 * n));
            let middle = end(&cut, &plan, at(0., 0.5, 0.5));
            assert_eq!(middle.kind, Kind::Through);
            assert!(middle.crossings.is_empty() && middle.passing.len() == 2);
            let points = legs(&middle, 0.1);
            assert!(has(&points, at(0., 0.4, 0.5)) && has(&points, at(0., 0.5, 0.4)));
            assert_eq!(plan.strips_only, None);
            // One half alone steps at the cut.
            let alone = strips(&cut, &halves[..1], 0.1, s, (2 * n + 1, n + 1));
            assert_eq!(kind(&cut, &alone, at(0., 0.5, 0.5)), Kind::Step);
        }
    }

    #[test]
    fn a_knot_tells_which_end_only_the_strips_round() {
        // The whole front of the polygonal handle and the uprights of its four tips: three
        // edges meet at each tip, and the inner arc's corners are concave joins.
        let handle = plate(&corners(&POLY_C), 3, 0.1);
        let mut ids = edges_where(&handle, front(0.1));
        for (x, y) in [(0.37, 0.82), (0.37, 0.2), (0.37, 0.32), (0.37, 0.7)] {
            ids.push(edge_at(&handle, at(x, y, 0.05), at(x, y, -0.05)));
        }
        let analysis = analysis(&handle, &ids, 2);
        assert!(matches!(analysis.route, Route::Cuts(Cause::Knot(_))));
        let inner = edges_where(&handle, |a, b| {
            front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
        });
        // The same edge at any width, also past where the concave joins stop fitting on the
        // 0.1 uprights.
        let first = analysis.at(&handle, 0.01, tolerance(&handle)).strips_only;
        assert!(first.is_some_and(|e| inner.contains(&e)), "{first:?}");
        for width in [0.05, 0.08, 0.1, 0.12, 0.2] {
            let plan = analysis.at(&handle, width, tolerance(&handle));
            assert_eq!(plan.strips_only, first, "{width}");
        }
        assert!(
            analysis
                .at(&handle, 0.12, tolerance(&handle))
                .ends
                .is_empty()
        );
        // The outer arc alone has no such end.
        let outer = edges_where(&handle, |a, b| {
            front(0.1)(a, b) && r_c(a) > 0.24 && r_c(b) > 0.24
        });
        assert_eq!(strips(&handle, &outer, 0.01, 1, (9, 8)).strips_only, None);
    }

    #[test]
    fn a_step_whose_plane_fails_offers_no_width() {
        // Two notches whose outline comes back ahead of the plane of the step at every width:
        // a V in a square (289°) and a 300° one. The other end of the edge slides.
        let cases = [
            (
                vec![(0., 0.), (1., 0.), (1., 1.), (0.5, 0.3), (0., 1.)],
                0.1,
                at(1., 1., 0.05),
                at(0.5, 0.3, 0.05),
                at(0., 1., 0.05),
            ),
            (
                vec![
                    (0., 0.),
                    (2., 0.),
                    (2., 1.866),
                    (1.5, 1.866),
                    (1., 1.),
                    (0.5, 1.866),
                    (0., 1.866),
                ],
                0.2,
                at(1.5, 1.866, 0.1),
                at(1., 1., 0.1),
                at(0.5, 1.866, 0.1),
            ),
        ];
        for (outline, thickness, from, notch, beyond) in cases {
            let plate = plate(&corners(&outline), 1, thickness);
            let edge = edge_at(&plate, from, notch);
            let analysis = analysis(&plate, &[edge], 2);
            assert_eq!(analysis.route, Route::Strips);
            for width in [0.02, 0.005, 0.001, 1e-4] {
                let plan = analysis.at(&plate, width, tolerance(&plate));
                assert_eq!(
                    plan.limits,
                    [Limit {
                        kind: LimitKind::Reach,
                        component: edge,
                        reached: Some(vertex_at(&plate, beyond)),
                        others: Vec::new(),
                        fits: None,
                    }],
                    "{notch} at {width}"
                );
                assert_eq!(kind(&plate, &plan, from), Kind::Slide);
                // The reflex corner is the strips' at every width, though they stop there.
                assert_eq!(plan.strips_only, Some(edge));
            }
        }
    }

    #[test]
    fn limits_offer_only_widths_below_the_refused_one() {
        // The arm of the L shrunk to a hundredth far from the origin, the notch plates, the
        // cube and the triangle, at widths past their limits.
        let l = plate(&corners(&L_PLATE), 1, 0.1);
        let arm = edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05));
        let small = moved(&l, None, 0.01, 10.);
        let cube = cube();
        let one = edge_at(&cube, at(0.5, 0.5, 0.5), at(0.5, 0.5, -0.5));
        let notch = plate(
            &corners(&[(0., 0.), (1., 0.), (1., 1.), (0.5, 0.3), (0., 1.)]),
            1,
            0.1,
        );
        let v = edge_at(&notch, at(1., 1., 0.05), at(0.5, 0.3, 0.05));
        let cases: [(&EditableMesh, Id, &[f64]); 4] = [
            (&small, arm, &[0.0002, 0.001, 0.003]),
            (&l, arm, &[0.06, 0.1, 0.3, 0.5]),
            (&cube, one, &[0.6, 1., 2.]),
            (&notch, v, &[0.05, 0.2, 0.5, 0.9]),
        ];
        for (mesh, edge, widths) in cases {
            let analysis = analysis(mesh, &[edge], 2);
            for &width in widths {
                let plan = analysis.at(mesh, width, tolerance(mesh));
                for limit in &plan.limits {
                    assert!(
                        limit.fits.is_none_or(|f| f > 0. && f < width),
                        "{width}: {limit:?}"
                    );
                }
            }
        }
    }

    /// `mesh` turned by 0.7 rad about (1, 2, 3) when `turned`, scaled by `scale` and moved by
    /// `by` on each axis, with the same ids.
    fn moved(mesh: &EditableMesh, turned: Option<f32>, scale: f32, by: f32) -> EditableMesh {
        let turn = Mat4::from_axis_angle(Vec3::new(1., 2., 3.).normalize(), turned.unwrap_or(0.));
        let transform =
            Mat4::from_translation(Vec3::splat(by)) * turn * Mat4::from_scale(Vec3::splat(scale));
        let mut data = mesh.data().clone();
        for vertex in &mut data.vertices {
            vertex.position = transform
                .transform_point3(Vec3::from(vertex.position))
                .to_array();
        }
        EditableMesh::new(data).unwrap()
    }

    #[test]
    fn where_the_piece_sits_does_not_change_the_ends() {
        let l = plate(&corners(&L_PLATE), 1, 0.1);
        let arm = edge_at(&l, at(0.6, 0.2, 0.05), at(0.2, 0.2, 0.05));
        let arms = vec![arm, edge_at(&l, at(0.2, 0.2, 0.05), at(0.2, 0.6, 0.05))];
        let handle = plate(&corners(&POLY_C), 3, 0.1);
        let inner = edges_where(&handle, |a, b| {
            front(0.1)(a, b) && r_c(a) < 0.24 && r_c(b) < 0.24
        });
        let cube = cube();
        let pair = vec![
            edge_at(&cube, at(0.5, 0.5, 0.5), at(0.5, 0.5, -0.5)),
            edge_at(&cube, at(0.5, 0.5, 0.5), at(-0.5, 0.5, 0.5)),
        ];
        // C3, C4, C2b and G3 with two edges.
        let cases = [
            ("C3", &l, vec![arm], 0.02, 1),
            ("C4", &l, arms, 0.02, 3),
            ("C2b", &handle, inner, 0.01, 1),
            ("G3", &cube, pair, 0.1, 3),
        ];
        let ends = |plan: &Plan| -> Vec<(Id, Kind, Option<StepWhy>)> {
            plan.ends
                .iter()
                .map(|e| (e.vertex, e.kind, e.why))
                .collect()
        };
        for (name, mesh, ids, width, s) in cases {
            let (base, plan) = planned(mesh, &ids, width, s);
            assert_eq!(base.route, Route::Strips, "{name}");
            assert!(plan.limits.is_empty(), "{name}: {:?}", plan.limits);
            let expected = (ends(&plan), base.counts(&plan));
            for turned in [None, Some(0.7)] {
                for scale in [1., 0.1, 0.01] {
                    for by in [0., 1., 10., 100.] {
                        let at = format!("{name} turned {turned:?}, × {scale}, + {by}");
                        let copy = moved(mesh, turned, scale, by);
                        let selection = Selection {
                            mode: Mode::Edge,
                            ids: ids.clone(),
                            through: false,
                        };
                        let analysis = Analysis::new(&copy, &selection, s)
                            .unwrap_or_else(|r| panic!("{at}: {}", r.message));
                        assert_eq!(analysis.route, Route::Strips, "{at}");
                        let plan = analysis.at(&copy, width * f64::from(scale), tolerance(&copy));
                        assert!(plan.limits.is_empty(), "{at}: {:?}", plan.limits);
                        assert_eq!((ends(&plan), analysis.counts(&plan)), expected, "{at}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_strip_vanishes_at_the_inradius() {
        // A flat triangle with its front loop: the strips close in at the circle inscribed in
        // the cap, (2 · area / perimeter).
        let triangle = plate(&corners(&[(0., 0.), (1., 0.), (0.5, 0.2)]), 1, 0.5);
        let loop_ = edges_where(&triangle, front(0.5));
        assert_eq!(loop_.len(), 3);
        strips(&triangle, &loop_, 0.09, 1, (3, 3));
        let (analysis, plan) = planned(&triangle, &loop_, 0.1, 1);
        assert!(!plan.limits.is_empty());
        assert!(
            plan.limits
                .iter()
                .all(|l| l.kind == LimitKind::Overlap && l.others.len() == 2)
        );
        let fits = plan
            .limits
            .iter()
            .filter_map(|l| l.fits)
            .fold(f64::INFINITY, f64::min);
        let side = (0.25f64 + 0.04).sqrt();
        let inradius = 0.2 / (1. + 2. * side);
        assert!(
            fits < inradius && fits > inradius * 0.99,
            "{fits} {inradius}"
        );
        let below = super::super::below(fits as f32).parse::<f64>().unwrap();
        let again = analysis.at(&triangle, below, tolerance(&triangle));
        assert!(again.limits.is_empty(), "{below}: {:?}", again.limits);
    }

    #[test]
    fn two_pieces_touching_at_a_corner_are_refused() {
        use crate::geometry::{Corner, MeshData};
        let mut data = MeshData::default();
        let mut ids = Vec::new();
        for p in [
            [0., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            [-1., 0., 0.],
            [0., -1., 0.],
            [0., 0., -1.],
        ] {
            ids.push(data.add_vertex(Vec3::from_array(p)).unwrap());
        }
        let corner = |v: Id| Corner {
            vertex: v,
            uv: [0.; 2],
            normal: None,
        };
        for [a, b, c] in [
            [0, 2, 1],
            [0, 1, 3],
            [0, 3, 2],
            [1, 2, 3],
            [0, 4, 5],
            [0, 6, 4],
            [0, 5, 6],
            [4, 6, 5],
        ] {
            data.add_face(vec![corner(ids[a]), corner(ids[b]), corner(ids[c])])
                .unwrap();
        }
        data.complete_edges().unwrap();
        let mesh = EditableMesh::new(data).unwrap();
        let edge = edge_at(&mesh, Vec3::ZERO, Vec3::X);
        let selection = Selection {
            mode: Mode::Edge,
            ids: vec![edge],
            through: false,
        };
        let refusal = Analysis::new(&mesh, &selection, 2).unwrap_err();
        assert_eq!(refusal.message, JUNCTION_UNSUPPORTED);
        assert_eq!(refusal.component, Some(edge));
        // The edge between X and Y ends on ordinary corners.
        let far = edge_at(&mesh, Vec3::X, Vec3::Y);
        assert_eq!(analysis(&mesh, &[far], 2).route, Route::Strips);
    }
}
