//! Bevels by clipping: each selected edge or corner becomes planes along its circular
//! profile, and each plane clips the piece in turn. Intersections of neighboring profiles form
//! closed miters instead of disconnected strips.
//!
//! A plane removes only what descends from the corner it rounds, so the rest of the piece may
//! stand above it: a block risen from a wider base rounds like a cube. Where a rounded edge
//! ends on a face outside its own two (the floor a block stands on), that face keeps its
//! outline and a filler closes the gap the missing corner leaves on it.
use super::{
    super::{
        ComponentId as Id, Corner, EditableMesh, Face, MeshData, pair,
        selection::{Mode, Selection},
    },
    Clock, JUNCTION, Piece, REACH, Refusal, below,
};
use glam::{Vec2, Vec3};
use std::collections::{HashMap, HashSet};
#[derive(Clone, Copy)]
struct Plane {
    normal: Vec3,
    distance: f32,
}
/// The corner a plane rounds.
struct Owner {
    /// The selected edge or vertex.
    selected: Id,
    /// The point the profile grows from with the width: a point of the edge, or the vertex.
    /// Every plane of the corner keeps its normal at any width, and its distance from here
    /// grows in proportion to it.
    origin: Vec3,
    /// Vertices of the selection the plane may remove, with whatever earlier planes left of them.
    corners: Vec<Id>,
    /// For an edge: a point of it and the normals of its two faces. Faces outside the two
    /// planes are not part of the corner. A vertex has none: every face around it is cut.
    wedge: Option<(Vec3, Vec3, Vec3)>,
}
/// A filler that would not be flat. The faces around the corner are flat by then (folded ones
/// are refused first): the rounded edge ends on a corner of the concave side of an outline, as
/// a cap edge of an L or a C ending where the outline turns in. No width helps.
const UNEVEN: &str = "O arredondamento termina numa quina côncava do contorno, onde a junção não ficaria plana. Arredonde arestas cujas pontas sejam quinas convexas.";
/// Whether the two faces of an edge meet pointing out of the piece.
fn convex(mesh: &EditableMesh, edge: usize) -> bool {
    let [(first, _), (second, corner)] = mesh.prepared().incident_faces[edge][..] else {
        return false;
    };
    let corners = &mesh.data().faces[second].corners;
    let from = mesh.position(corners[corner].vertex).unwrap();
    let to = mesh
        .position(corners[(corner + 1) % corners.len()].vertex)
        .unwrap();
    // The inside of a face is to the left of its outline.
    let inward = face_normal(mesh, second).cross(to - from);
    face_normal(mesh, first).dot(inward) < 0.
}
/// Whether the clip rounds `edge` itself: between two faces, neither flat nor folded back, and
/// convex. The same test as `cut`, in the same f32.
pub(super) fn rounds(mesh: &EditableMesh, edge: usize) -> bool {
    let uses = &mesh.prepared().incident_faces[edge];
    if uses.len() != 2 {
        return false;
    }
    let angle = face_normal(mesh, uses[0].0)
        .dot(face_normal(mesh, uses[1].0))
        .clamp(-1., 1.)
        .acos();
    (0.001..=std::f32::consts::PI - 0.001).contains(&angle) && convex(mesh, edge)
}
fn face_normal(mesh: &EditableMesh, fi: usize) -> Vec3 {
    mesh.prepared().face_normals[fi]
}
fn plane_through(a: Vec3, b: Vec3, c: Vec3, outward: Vec3) -> Result<Plane, String> {
    let mut normal = (b - a)
        .cross(c - a)
        .try_normalize()
        .ok_or("Perfil degenerado.")?;
    if normal.dot(outward) < 0. {
        normal = -normal;
    }
    Ok(Plane {
        normal,
        distance: normal.dot(a),
    })
}
/// Why one plane could not cut: the message and, for [`REACH`], the vertex above it.
struct Stop {
    message: String,
    reached: Option<(Id, Vec3)>,
}
impl From<String> for Stop {
    fn from(message: String) -> Self {
        Self {
            message,
            reached: None,
        }
    }
}
impl From<&str> for Stop {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}
/// The shortest edge of the surface at any of `corners`, with its length.
fn nearest(mesh: &EditableMesh, loose_edges: &HashSet<Id>, corners: &[Id]) -> (Option<Id>, f32) {
    mesh.data()
        .edges
        .iter()
        .filter(|e| !loose_edges.contains(&e.id))
        .filter(|e| e.vertices.iter().any(|v| corners.contains(v)))
        .map(|e| {
            let length = mesh
                .position(e.vertices[0])
                .unwrap()
                .distance(mesh.position(e.vertices[1]).unwrap());
            (Some(e.id), length)
        })
        .fold((None, f32::INFINITY), |least, each| {
            if each.1 < least.1 { each } else { least }
        })
}
/// The corners each selected edge or vertex rounds: the ends of an edge, or the vertex. None
/// when a selected component is missing.
fn corners_of(mesh: &EditableMesh, selection: &Selection, id: Id) -> Option<Vec<Id>> {
    if selection.mode == Mode::Edge {
        Some(mesh.edge(id)?.vertices.to_vec())
    } else {
        mesh.position(id)?;
        Some(vec![id])
    }
}
/// The selected edge or vertex whose corners hold the shortest edge of the surface, that edge
/// and its length: what the clip's rule of 45 % of the shortest edge at each selected corner
/// stops first. None when a selected component is missing or no edge is at any corner.
fn tightest(mesh: &EditableMesh, selection: &Selection, piece: &Piece) -> Option<(Id, Id, f32)> {
    let mut least: Option<(Id, Id, f32)> = None;
    for &id in &selection.ids {
        let corners = corners_of(mesh, selection, id)?;
        if let (Some(edge), length) = nearest(mesh, &piece.loose_edges, &corners)
            && least.is_none_or(|(_, _, shortest)| length < shortest)
        {
            least = Some((id, edge, length));
        }
    }
    least
}
/// The widest width the clip's rule of 45 % of the shortest edge at each selected corner lets
/// through, as the number its refusal shows: an estimate, since other corners may still limit.
/// None when a selected component is missing.
pub(super) fn widest(mesh: &EditableMesh, selection: &Selection, piece: &Piece) -> Option<f32> {
    offered(mesh, selection, piece).map(|(width, _)| width)
}
/// [`widest`] with the number as its refusal writes it, by [`below`].
pub(super) fn offered(
    mesh: &EditableMesh,
    selection: &Selection,
    piece: &Piece,
) -> Option<(f32, String)> {
    for &id in &selection.ids {
        corners_of(mesh, selection, id)?;
    }
    let (_, _, shortest) = tightest(mesh, selection, piece)?;
    let text = below(shortest * 0.45);
    text.parse()
        .ok()
        .filter(|w: &f32| *w > 0.)
        .map(|width| (width, text))
}
/// Rounds every selected edge or vertex of `mesh` by clipping, in the order of the selection,
/// and answers the clipped data before it is closed.
pub(super) fn cut(
    mesh: &EditableMesh,
    selection: &Selection,
    width: f32,
    segments: u32,
    piece: &Piece,
    clock: &Clock,
) -> Result<MeshData, Refusal> {
    let loose_edges = &piece.loose_edges;
    let tolerance = piece.tolerance;
    let mut planes = Vec::new();
    let mut owners = Vec::new();
    for &id in &selection.ids {
        // each component scans the edges of the piece
        clock.check()?;
        let (created, corner_ids, wedge, origin) = if selection.mode == Mode::Edge {
            let ei = *mesh.prepared().edges.get(&id).ok_or("Aresta ausente.")?;
            let edge = &mesh.data().edges[ei];
            let a = mesh.position(edge.vertices[0]).unwrap();
            let b = mesh.position(edge.vertices[1]).unwrap();
            let uses = &mesh.prepared().incident_faces[ei];
            if uses.len() != 2 {
                return Err(
                    "Uma aresta selecionada está solta; arredondar requer uma quina entre duas faces."
                        .into(),
                );
            }
            let n0 = face_normal(mesh, uses[0].0);
            let n1 = face_normal(mesh, uses[1].0);
            let dot = n0.dot(n1).clamp(-1., 1.);
            let angle = dot.acos();
            if !(0.001..=std::f32::consts::PI - 0.001).contains(&angle) {
                return Err("Esta aresta é plana ou degenerada; escolha uma quina convexa.".into());
            }
            if !convex(mesh, ei) {
                return Err(
                    "Uma aresta selecionada é côncava: arredondar aceita quinas que apontam para fora da peça."
                        .into(),
                );
            }
            let radius = width / (angle * 0.5).tan();
            let center = a - (n0 + n1) * radius / (1. + dot);
            let tangent = (n1 - n0 * dot).normalize();
            let created = (0..segments)
                .map(|i| {
                    let theta = (i as f32 + 0.5) * angle / segments as f32;
                    let normal = n0 * theta.cos() + tangent * theta.sin();
                    Plane {
                        normal,
                        distance: normal.dot(center)
                            + radius * (angle / (2. * segments as f32)).cos(),
                    }
                })
                .collect::<Vec<_>>();
            let _ = b;
            (created, edge.vertices.to_vec(), Some((a, n0, n1)), a)
        } else {
            let p = mesh.position(id).ok_or("Vértice ausente.")?;
            let neighbors = mesh
                .data()
                .edges
                .iter()
                .filter(|e| !loose_edges.contains(&e.id))
                .filter_map(|e| {
                    if e.vertices[0] == id {
                        Some(e.vertices[1])
                    } else if e.vertices[1] == id {
                        Some(e.vertices[0])
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            if neighbors.len() != 3 {
                return Err("Arredondar vértice aceita cantos convexos de três arestas, como cubos e prismas. Esta valência precisa de uma operação diferente.".into());
            }
            if neighbors.iter().any(|&other| {
                mesh.prepared()
                    .edge_pairs
                    .get(&pair([id, other]))
                    .is_none_or(|&edge| !convex(mesh, edge))
            }) {
                return Err(
                    "Um canto selecionado tem aresta côncava: arredondar aceita cantos que apontam para fora da peça."
                        .into(),
                );
            }
            let ends = neighbors
                .iter()
                .map(|v| p + (mesh.position(*v).unwrap() - p).normalize() * width)
                .collect::<Vec<_>>();
            let [a, b, c] = [ends[0], ends[1], ends[2]];
            let outward = (p - (a + b + c) / 3.).normalize_or_zero();
            let base = plane_through(a, b, c, outward)?;
            let u = b - a;
            let v = c - a;
            let cross = u.cross(v);
            let circumcenter = a
                + (v.cross(cross) * u.length_squared() + cross.cross(u) * v.length_squared())
                    / (2. * cross.length_squared());
            let cr = circumcenter.distance(a);
            let rise = (base.normal.dot(p) - base.distance) * 0.5;
            if !rise.is_finite() || rise < tolerance || cr < rise {
                return Err("O canto não possui um perfil convexo estável.".into());
            }
            let depth = (cr * cr - rise * rise) / (2. * rise);
            let center = circumcenter - base.normal * depth;
            let radius = (cr * cr + depth * depth).sqrt();
            let sample = |i: u32, j: u32| {
                let s = segments as f32;
                let q = a + (b - a) * (i as f32 / s) + (c - a) * (j as f32 / s);
                center + (q - center).normalize() * radius
            };
            let mut created = Vec::new();
            for i in 0..segments {
                for j in 0..segments - i {
                    created.push(plane_through(
                        sample(i, j),
                        sample(i + 1, j),
                        sample(i, j + 1),
                        outward,
                    )?);
                    if i + j + 1 < segments {
                        created.push(plane_through(
                            sample(i + 1, j),
                            sample(i + 1, j + 1),
                            sample(i, j + 1),
                            outward,
                        )?);
                    }
                }
            }
            (created, vec![id], None, p)
        };
        // A strict neighborhood bound prevents opposite bevels consuming the intervening face.
        let (_, nearest) = nearest(mesh, loose_edges, &corner_ids);
        if width >= nearest * 0.45 {
            // The width offered is the one the whole selection lets through, and the refusal
            // names the selected corner with the shortest edge, which sets it.
            let (component, edge, shortest) = tightest(mesh, selection, piece)
                .map_or((id, None, nearest), |(c, e, l)| (c, Some(e), l));
            let mut refusal = Refusal::from(format!(
                "Largura excessiva: use no máximo {} unidade(s) nesta seleção para evitar sobreposição; outras quinas ainda podem limitar.",
                super::comma(&below(shortest * 0.45))
            ));
            refusal.component = Some(component);
            refusal.shortest = edge.map(|edge| (edge, shortest));
            return Err(refusal);
        }
        planes.extend(created.into_iter().map(|plane| (plane, owners.len())));
        owners.push(Owner {
            selected: id,
            origin,
            corners: corner_ids,
            wedge,
        });
    }
    // Which selected corners each vertex descends from. A plane removes only its own.
    let mut lineage = HashMap::<Id, Vec<Id>>::new();
    for &corner in owners.iter().flat_map(|owner| &owner.corners) {
        lineage.entry(corner).or_insert_with(|| vec![corner]);
    }
    let mut data = mesh.data().clone();
    for &(plane, owner) in &planes {
        // each plane goes over the whole piece, which grows with every cut
        clock.check()?;
        clip(
            &mut data,
            plane,
            &owners[owner],
            tolerance,
            &piece.protected_vertices,
            &mut lineage,
        )
        .map_err(|stop| {
            let at = Located {
                owners: &owners,
                planes: &planes,
                lineage: &lineage,
                mesh,
                tolerance,
            };
            at.refusal(stop, owner, width)
        })?;
    }
    Ok(data)
}
/// What a refusal of the clip reads to say where it stopped.
struct Located<'a> {
    owners: &'a [Owner],
    planes: &'a [(Plane, usize)],
    lineage: &'a HashMap<Id, Vec<Id>>,
    mesh: &'a EditableMesh,
    tolerance: f32,
}
impl Located<'_> {
    /// The refusal of `stop`, met by a plane of `owners[owner]` at `width`: that corner and,
    /// for a vertex it would reach, the vertex and the width that keeps clear of it, or, when
    /// no width does, a refusal that says what to change instead of the width.
    fn refusal(&self, stop: Stop, owner: usize, width: f32) -> Refusal {
        let Self {
            owners,
            planes,
            lineage,
            mesh,
            tolerance,
        } = *self;
        let mut refusal = Refusal::from(stop.message);
        refusal.component = Some(owners[owner].selected);
        let Some((vertex, position)) = stop.reached else {
            return refusal;
        };
        if mesh.position(vertex).is_some() {
            refusal.reached = Some(vertex);
        } else {
            // Made by an earlier plane: the corners it descends from.
            let from = lineage.get(&vertex).cloned().unwrap_or_default();
            refusal.reached_from = owners
                .iter()
                .enumerate()
                .filter(|(i, other)| *i != owner && other.corners.iter().any(|c| from.contains(c)))
                .map(|(_, other)| other.selected)
                .collect();
            // That vertex slides along its side as the width changes, so the width that keeps
            // clear of it is not the one found below for a vertex that stays put: none is
            // offered.
            return refusal;
        }
        // Each plane of the corner moves away from its origin in proportion to the width: the
        // vertex of the piece, which stays put, stays below all of them up to the narrowest
        // width found here.
        let own = &owners[owner];
        let clears = planes
            .iter()
            .filter(|(_, of)| *of == owner)
            .filter_map(|(plane, _)| {
                let depth = plane.normal.dot(own.origin) - plane.distance;
                (depth > 0.).then(|| width * plane.normal.dot(own.origin - position) / depth)
            })
            .fold(f32::INFINITY, f32::min);
        // A vertex as far out as the corner, or nearer to it than the least distance the bevel
        // keeps between points, is reached at every width: reducing it leads nowhere.
        if clears.is_finite() && clears <= 10. * tolerance {
            refusal.message = match own.wedge {
                Some(_) if self.in_line(own, position) => super::NO_WIDTH_LINE,
                Some(_) => super::NO_WIDTH_EDGE,
                None => super::NO_WIDTH_VERTEX,
            }
            .into();
        } else if clears.is_finite() && clears < width {
            refusal.clears = Some(below(clears));
        }
        refusal
    }
    /// Whether `position` lies on the line of the selected edge `own` rounds, past its ends.
    fn in_line(&self, own: &Owner, position: Vec3) -> bool {
        let [Some(a), Some(b)] = [own.corners[0], own.corners[1]].map(|c| self.mesh.position(c))
        else {
            return false;
        };
        let Some(direction) = (b - a).try_normalize() else {
            return false;
        };
        (position - a).cross(direction).length() <= 10. * self.tolerance
    }
}
fn outline_normal(face: &Face, positions: &HashMap<Id, Vec3>) -> Vec3 {
    let count = face.corners.len();
    (0..count)
        .map(|i| {
            positions[&face.corners[i].vertex]
                .cross(positions[&face.corners[(i + 1) % count].vertex])
        })
        .sum::<Vec3>()
        .normalize_or_zero()
}
/// Which corners of `face` the plane takes away, and whether it left any that it could reach.
/// A run of reachable corners stays when the face there lies outside the two faces of the
/// rounded edge: it is the surface the edge ends on, not part of the corner.
fn taken(
    face: &Face,
    cut: &HashSet<Id>,
    positions: &HashMap<Id, Vec3>,
    plane: Plane,
    owner: &Owner,
    tolerance: f32,
) -> Result<(Vec<bool>, bool), Stop> {
    let count = face.corners.len();
    let reached: Vec<bool> = face
        .corners
        .iter()
        .map(|c| cut.contains(&c.vertex))
        .collect();
    let mut taken = reached.clone();
    let mut kept = false;
    if reached.iter().all(|r| *r) || !reached.iter().any(|r| *r) {
        return Ok((taken, kept));
    }
    let point = |i: usize| positions[&face.corners[i % count].vertex];
    let normal = outline_normal(face, positions);
    // A point of the face beside the side from `from` to `to`, a quarter of the way from `at`.
    let outside = |at: usize, from: usize, to: usize| {
        owner.wedge.is_some_and(|(origin, first, second)| {
            let other = if at == from { to } else { from };
            let inward = normal.cross(point(to) - point(from)).normalize_or_zero();
            let sample =
                point(at) + (point(other) - point(at)) * 0.25 + inward * tolerance * 50. - origin;
            first.dot(sample) > tolerance * 5. || second.dot(sample) > tolerance * 5.
        })
    };
    for start in 0..count {
        let before = (start + count - 1) % count;
        if !reached[start] || reached[before] {
            continue;
        }
        let mut end = start;
        while reached[(end + 1) % count] {
            end = (end + 1) % count;
        }
        let after = (end + 1) % count;
        if outside(start, before, start) || outside(end, end, after) {
            kept = true;
            let mut i = start;
            loop {
                taken[i] = false;
                if i == end {
                    break;
                }
                i = (i + 1) % count;
            }
        } else if let Some(&i) = [before, after]
            .iter()
            .find(|&&i| plane.normal.dot(point(i)) - plane.distance > tolerance)
        {
            return Err(Stop {
                message: REACH.into(),
                reached: Some((face.corners[i].vertex, point(i))),
            });
        }
    }
    Ok((taken, kept))
}
/// Closes what the kept corners left open: each path of open sides from the plane, through
/// corners above it, back to the plane becomes a face. Its last side lies on the plane, where
/// the cap of the cut joins it.
fn fill_gaps(
    data: &mut MeshData,
    positions: &HashMap<Id, Vec3>,
    plane: Plane,
    tolerance: f32,
) -> Result<(), String> {
    let on_plane =
        |v: Id| (plane.normal.dot(positions[&v]) - plane.distance).abs() <= tolerance * 2.;
    let mut uses = HashMap::<[Id; 2], (usize, [Id; 2])>::new();
    let mut templates = HashMap::<Id, Corner>::new();
    for face in &data.faces {
        let count = face.corners.len();
        for (i, a) in face.corners.iter().enumerate() {
            let b = &face.corners[(i + 1) % count];
            templates.entry(a.vertex).or_insert_with(|| a.clone());
            uses.entry(pair([a.vertex, b.vertex]))
                .or_insert((0, [a.vertex, b.vertex]))
                .0 += 1;
        }
    }
    // The gap runs against the face that has the open side. Open sides on the plane are the
    // cap's, unless they lie along the side that closes a filler: an earlier filler ends there.
    let mut next = HashMap::new();
    let mut along = HashMap::new();
    let mut against = HashMap::new();
    for (count, [a, b]) in uses.into_values() {
        if count != 1 {
            continue;
        }
        if on_plane(a) && on_plane(b) {
            along.insert(b, a);
            against.insert(a, b);
        } else if next.insert(b, a).is_some() {
            return Err(JUNCTION.into());
        }
    }
    // Whether `point` lies on the straight side from `from` to `to`, strictly between them.
    let between = |point: Id, from: Id, to: Id| {
        let side = positions[&to] - positions[&from];
        let offset = positions[&point] - positions[&from];
        let t = offset.dot(side) / side.length_squared().max(1e-12);
        t > 0. && t < 1. && (offset - side * t).length() <= tolerance * 4.
    };
    let mut starts: Vec<Id> = next.keys().copied().filter(|v| on_plane(*v)).collect();
    starts.sort_unstable();
    let mut used = 0;
    for start in starts {
        let mut ids = vec![start];
        let mut current = start;
        loop {
            current = *next.get(&current).ok_or(JUNCTION)?;
            ids.push(current);
            used += 1;
            if on_plane(current) {
                break;
            }
            if ids.len() > next.len() + 1 {
                return Err(JUNCTION.into());
            }
        }
        // The closing side goes straight from the last corner to the first. A corner another
        // face already has on that stretch joins the outline, or the two would overlap there.
        loop {
            let (first, last) = (ids[0], *ids.last().unwrap());
            if let Some(&corner) = along.get(&last)
                && !ids.contains(&corner)
                && between(corner, last, first)
            {
                ids.push(corner);
            } else if let Some(&corner) = against.get(&first)
                && !ids.contains(&corner)
                && between(corner, last, first)
            {
                ids.insert(0, corner);
            } else {
                break;
            }
        }
        let points: Vec<Vec3> = ids.iter().map(|id| positions[id]).collect();
        let normal = (0..points.len())
            .map(|i| points[i].cross(points[(i + 1) % points.len()]))
            .sum::<Vec3>()
            .try_normalize()
            .ok_or(JUNCTION)?;
        if points
            .iter()
            .any(|p| normal.dot(*p - points[0]).abs() > tolerance * 10.)
        {
            return Err(UNEVEN.into());
        }
        data.add_face(ids.iter().map(|id| templates[id].clone()).collect())?;
    }
    if used != next.len() {
        return Err(JUNCTION.into());
    }
    Ok(())
}
/// Whether the outline of a cap turns one way only and never doubles back on itself.
fn turns_one_way(points: &[Vec3], normal: Vec3, tolerance: f32) -> bool {
    let count = points.len();
    let mut way = 0.;
    for i in 0..count {
        let first = points[i] - points[(i + count - 1) % count];
        let second = points[(i + 1) % count] - points[i];
        if first.length() < tolerance * 10. || second.length() < tolerance * 10. {
            continue;
        }
        let (first, second) = (first.normalize(), second.normalize());
        let turn = normal.dot(first.cross(second));
        if turn.abs() < 1e-3 {
            if first.dot(second) < 0. {
                return false;
            }
        } else if way * turn < 0. {
            return false;
        } else {
            way = turn;
        }
    }
    true
}
fn clip(
    data: &mut MeshData,
    plane: Plane,
    owner: &Owner,
    tolerance: f32,
    protected_vertices: &HashSet<Id>,
    lineage: &mut HashMap<Id, Vec<Id>>,
) -> Result<(), Stop> {
    let mut positions = data
        .vertices
        .iter()
        .map(|v| (v.id, Vec3::from(v.position)))
        .collect::<HashMap<_, _>>();
    let distance = |p: Vec3| plane.normal.dot(p) - plane.distance;
    // Above the plane and descended from this corner. Anything else above it is another part
    // of the piece, which the plane only happens to pass through.
    let cut: HashSet<Id> = data
        .faces
        .iter()
        .flat_map(|f| &f.corners)
        .map(|c| c.vertex)
        .filter(|v| {
            distance(positions[v]) > tolerance
                && lineage
                    .get(v)
                    .is_some_and(|from| from.iter().any(|c| owner.corners.contains(c)))
        })
        .collect();
    if cut.is_empty() {
        return Ok(());
    }
    let mut intersections = HashMap::new();
    let mut faces: Vec<Face> = Vec::new();
    // Sides between a kept corner and one below the plane, which the face across may cut:
    // the face, the place in its outline and the two ends.
    let mut splits: Vec<(usize, usize, Corner, Corner)> = Vec::new();
    let mut kept_any = false;
    for face in std::mem::take(&mut data.faces) {
        let (taken, kept) = taken(&face, &cut, &positions, plane, owner, tolerance)?;
        kept_any |= kept;
        let count = face.corners.len();
        let first_split = splits.len();
        let mut out = Vec::new();
        for i in 0..count {
            let (a, b) = (&face.corners[i], &face.corners[(i + 1) % count]);
            let da = distance(positions[&a.vertex]);
            let db = distance(positions[&b.vertex]);
            let ia = !taken[i];
            let ib = !taken[(i + 1) % count];
            if ia && out.last().is_none_or(|c: &Corner| c.vertex != a.vertex) {
                out.push(a.clone());
            }
            if ia && ib && cut.contains(&a.vertex) != cut.contains(&b.vertex) {
                splits.push((faces.len(), out.len(), a.clone(), b.clone()));
            }
            if ia != ib {
                let t = if da.abs() <= tolerance {
                    0.
                } else if db.abs() <= tolerance {
                    1.
                } else {
                    (da / (da - db)).clamp(0., 1.)
                };
                let vertex = if da.abs() <= tolerance {
                    a.vertex
                } else if db.abs() <= tolerance {
                    b.vertex
                } else if let Some(&id) = intersections.get(&pair([a.vertex, b.vertex])) {
                    id
                } else {
                    let p = positions[&a.vertex].lerp(positions[&b.vertex], t);
                    let id = data.add_vertex(p)?;
                    positions.insert(id, p);
                    intersections.insert(pair([a.vertex, b.vertex]), id);
                    let mut from = lineage.get(&a.vertex).cloned().unwrap_or_default();
                    for corner in lineage.get(&b.vertex).into_iter().flatten() {
                        if !from.contains(corner) {
                            from.push(*corner);
                        }
                    }
                    lineage.insert(id, from);
                    id
                };
                let corner = Corner {
                    vertex,
                    uv: Vec2::from(a.uv).lerp(Vec2::from(b.uv), t).to_array(),
                    normal: a.normal.zip(b.normal).map(|(a, b)| {
                        Vec3::from(a)
                            .lerp(Vec3::from(b), t)
                            .normalize_or_zero()
                            .to_array()
                    }),
                };
                if out.last().is_none_or(|c: &Corner| c.vertex != vertex) {
                    out.push(corner);
                }
            }
        }
        if out
            .first()
            .zip(out.last())
            .is_some_and(|(a, b)| a.vertex == b.vertex)
        {
            out.pop();
        }
        if out.len() >= 3 {
            faces.push(Face {
                id: face.id,
                corners: out,
            });
        } else {
            splits.truncate(first_split);
        }
    }
    // From the last to the first, so that the places noted in each outline still hold.
    for (face, at, a, b) in splits.into_iter().rev() {
        let Some(&vertex) = intersections.get(&pair([a.vertex, b.vertex])) else {
            continue;
        };
        let (from, to) = (positions[&a.vertex], positions[&b.vertex]);
        let t = (positions[&vertex] - from).length() / (to - from).length().max(1e-12);
        let corners = &mut faces[face].corners;
        corners.insert(
            at.min(corners.len()),
            Corner {
                vertex,
                uv: Vec2::from(a.uv).lerp(Vec2::from(b.uv), t).to_array(),
                normal: a.normal.zip(b.normal).map(|(a, b)| {
                    Vec3::from(a)
                        .lerp(Vec3::from(b), t)
                        .normalize_or_zero()
                        .to_array()
                }),
            },
        );
    }
    data.faces = faces;
    if kept_any {
        fill_gaps(data, &positions, plane, tolerance)?;
    }
    // Find the actual open contour. Never sort disconnected cuts into an invented cap.
    let mut uses = HashMap::<[Id; 2], (usize, [Id; 2])>::new();
    for f in &data.faces {
        for (a, b) in f
            .corners
            .iter()
            .zip(f.corners.iter().cycle().skip(1))
            .take(f.corners.len())
        {
            if distance(positions[&a.vertex]).abs() <= tolerance * 2.
                && distance(positions[&b.vertex]).abs() <= tolerance * 2.
            {
                let v = uses
                    .entry(pair([a.vertex, b.vertex]))
                    .or_insert((0, [a.vertex, b.vertex]));
                v.0 += 1;
            }
        }
    }
    let mut border = uses
        .into_iter()
        .filter_map(|(_, (count, edge))| (count == 1).then_some(edge))
        .collect::<Vec<_>>();
    border.sort();
    if border.len() < 3 {
        return Err(
            "O perfil não formou uma borda fechada estável. Reduza os segmentos ou a largura."
                .into(),
        );
    }
    let first = border[0];
    let mut next = HashMap::new();
    for [a, b] in &border {
        if next.insert(*b, *a).is_some() {
            return Err("Junção ambígua neste perfil.".into());
        }
    }
    let mut ids = vec![first[1]];
    let mut current = first[0];
    while current != ids[0] {
        if ids.len() >= border.len() {
            return Err("Contorno interrompido no arredondamento.".into());
        }
        ids.push(current);
        current = *next
            .get(&current)
            .ok_or("Contorno aberto no arredondamento.")?;
    }
    if ids.len() != border.len() {
        return Err("O perfil cruzaria aberturas ou regiões desconectadas. Reduza a largura ou separe a operação.".into());
    }
    // With a kept corner the cut is no longer the section of a convex corner: make sure.
    let outline: Vec<Vec3> = ids.iter().map(|id| positions[id]).collect();
    if kept_any && !turns_one_way(&outline, plane.normal, tolerance) {
        return Err(JUNCTION.into());
    }
    data.add_face(
        ids.iter()
            .enumerate()
            .map(|(i, &vertex)| Corner {
                vertex,
                uv: [i as f32 / ids.len() as f32, 0.],
                normal: None,
            })
            .collect(),
    )?;
    let used = data
        .faces
        .iter()
        .flat_map(|f| f.corners.iter().map(|c| c.vertex))
        .collect::<HashSet<_>>();
    data.vertices
        .retain(|v| used.contains(&v.id) || protected_vertices.contains(&v.id));
    Ok(())
}
