//! Ordered component selection belongs to the editor, never the project or runtime.
use super::{ComponentId, EditableMesh, pair};
use std::collections::{HashMap, HashSet};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Object,
    Face,
    Edge,
    Vertex,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub mode: Mode,
    pub ids: Vec<ComponentId>,
    pub through: bool,
}
impl Selection {
    pub fn click(&mut self, id: Option<ComponentId>, toggle: bool) {
        if !toggle {
            self.ids.clear();
        }
        if let Some(id) = id {
            if toggle && self.ids.contains(&id) {
                self.ids.retain(|v| *v != id);
            } else {
                self.ids.push(id);
            }
        }
    }
    pub fn available(&self, mesh: &EditableMesh) -> Vec<ComponentId> {
        match self.mode {
            Mode::Object => vec![],
            Mode::Face => mesh.data().faces.iter().map(|v| v.id).collect(),
            Mode::Edge => mesh.data().edges.iter().map(|v| v.id).collect(),
            Mode::Vertex => mesh.data().vertices.iter().map(|v| v.id).collect(),
        }
    }
    pub fn sanitize(&mut self, mesh: &EditableMesh) {
        let all: HashSet<_> = self.available(mesh).into_iter().collect();
        let mut seen = HashSet::new();
        self.ids.retain(|id| all.contains(id) && seen.insert(*id));
    }
    pub fn invert(&mut self, mesh: &EditableMesh) {
        let old: HashSet<_> = self.ids.iter().copied().collect();
        self.ids = self
            .available(mesh)
            .into_iter()
            .filter(|id| !old.contains(id))
            .collect();
    }
    /// Grows the selection to the whole pieces it touches.
    pub fn select_linked(&mut self, mesh: &EditableMesh) {
        self.ids = linked(mesh, self.mode, &self.ids);
    }
    pub fn vertices(&self, mesh: &EditableMesh) -> Vec<ComponentId> {
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        let mut add = |id| {
            if seen.insert(id) {
                result.push(id);
            }
        };
        for id in &self.ids {
            match self.mode {
                Mode::Object => {}
                Mode::Vertex => {
                    if mesh.position(*id).is_some() {
                        add(*id);
                    }
                }
                Mode::Edge => {
                    if let Some(e) = mesh.edge(*id) {
                        for v in e.vertices {
                            add(v);
                        }
                    }
                }
                Mode::Face => {
                    if let Some(f) = mesh.face(*id) {
                        for c in &f.corners {
                            add(c.vertex);
                        }
                    }
                }
            }
        }
        result
    }
}

/// Every component of `mode` in the pieces `seeds` touch. A piece is what edges join, so a
/// click takes the same piece in every mode. The seeds come first, in their order, then the
/// rest in document order.
pub fn linked(mesh: &EditableMesh, mode: Mode, seeds: &[ComponentId]) -> Vec<ComponentId> {
    let mut selection = Selection {
        mode,
        ids: seeds.to_vec(),
        through: false,
    };
    selection.sanitize(mesh);
    let mut neighbors = HashMap::<ComponentId, Vec<ComponentId>>::new();
    for edge in &mesh.data().edges {
        let [a, b] = edge.vertices;
        neighbors.entry(a).or_default().push(b);
        neighbors.entry(b).or_default().push(a);
    }
    let mut pending = selection.vertices(mesh);
    let mut reached: HashSet<_> = pending.iter().copied().collect();
    while let Some(vertex) = pending.pop() {
        for &next in neighbors.get(&vertex).into_iter().flatten() {
            if reached.insert(next) {
                pending.push(next);
            }
        }
    }
    let data = mesh.data();
    let rest: Vec<ComponentId> = match mode {
        Mode::Object => vec![],
        Mode::Vertex => data.vertices.iter().map(|v| (v.id, v.id)).collect(),
        Mode::Edge => data.edges.iter().map(|e| (e.id, e.vertices[0])).collect(),
        Mode::Face => data
            .faces
            .iter()
            .map(|f| (f.id, f.corners[0].vertex))
            .collect(),
    }
    .into_iter()
    .filter(|(_, vertex)| reached.contains(vertex))
    .map(|(id, _)| id)
    .collect();
    let mut seen: HashSet<_> = selection.ids.iter().copied().collect();
    selection
        .ids
        .extend(rest.into_iter().filter(|id| seen.insert(*id)));
    selection.ids
}

/// `selection` with the edges that go on from the ends of its chains along the curves they
/// round, for a bevel that ends nowhere in a step: from each end, the next edge of one of the
/// two runs of coplanar faces beside it, while the outline turns less than `max_turn_degrees`
/// there, the edge is convex and its fold stays within 10° of the fold before it. It stops at
/// a real corner, where a chain closes into a loop or meets another, and before any vertex
/// would join three selected edges. The edges added follow the selection, end by end, in order
/// along the curve. Other modes are left as they are.
pub fn along_curve(mesh: &EditableMesh, selection: &Selection, max_turn_degrees: f32) -> Selection {
    let mut result = selection.clone();
    if selection.mode != Mode::Edge {
        return result;
    }
    result.sanitize(mesh);
    let prepared = mesh.prepared();
    let edges = &mesh.data().edges;
    let mut around = HashMap::<ComponentId, Vec<usize>>::new();
    for (i, e) in edges.iter().enumerate() {
        for vertex in e.vertices {
            around.entry(vertex).or_default().push(i);
        }
    }
    let mut taken = HashSet::new();
    let mut degree = HashMap::<ComponentId, usize>::new();
    for id in &result.ids {
        let index = prepared.edges[id];
        taken.insert(index);
        for vertex in edges[index].vertices {
            *degree.entry(vertex).or_default() += 1;
        }
    }
    let starts: Vec<(usize, ComponentId)> = result
        .ids
        .iter()
        .flat_map(|id| {
            let index = prepared.edges[id];
            edges[index].vertices.map(|vertex| (index, vertex))
        })
        .filter(|(_, vertex)| degree[vertex] == 1)
        .collect();
    let max_turn = f64::from(max_turn_degrees).to_radians();
    for (mut edge, mut vertex) in starts {
        // Another walk may have reached this end since.
        while degree[&vertex] == 1 {
            let Some(next) =
                super::bevel::continues(mesh, &around[&vertex], edge, vertex, max_turn)
            else {
                break;
            };
            let [a, b] = edges[next].vertices;
            let far = if a == vertex { b } else { a };
            if taken.contains(&next) || degree.get(&far).copied().unwrap_or(0) >= 2 {
                break;
            }
            taken.insert(next);
            *degree.entry(vertex).or_default() += 1;
            *degree.entry(far).or_default() += 1;
            result.ids.push(edges[next].id);
            (edge, vertex) = (next, far);
        }
    }
    result
}

fn faces_of(mesh: &EditableMesh, edge: usize) -> &[(usize, usize)] {
    &mesh.prepared().incident_faces[edge]
}
fn is_quad(mesh: &EditableMesh, face: usize) -> bool {
    mesh.data().faces[face].corners.len() == 4
}
/// The side of the quad `face` across from `edge`.
fn opposite(mesh: &EditableMesh, face: usize, edge: usize) -> Option<usize> {
    let corners = &mesh.data().faces[face].corners;
    let &(_, corner) = faces_of(mesh, edge).iter().find(|&&(f, _)| f == face)?;
    if corners.len() != 4 {
        return None;
    }
    mesh.prepared()
        .edge_pairs
        .get(&pair([
            corners[(corner + 2) % 4].vertex,
            corners[(corner + 3) % 4].vertex,
        ]))
        .copied()
}
fn across(mesh: &EditableMesh, edge: usize, face: usize) -> Option<usize> {
    faces_of(mesh, edge)
        .iter()
        .map(|&(f, _)| f)
        .find(|&f| f != face)
}
/// Crosses quads from `start` into `face`: each face crossed and the edge it leads to. Ends at a
/// border, at a face that is not a quad or back at `start`, and then says the strip is closed.
fn strip(
    mesh: &EditableMesh,
    start: usize,
    mut face: Option<usize>,
) -> (Vec<(usize, usize)>, bool) {
    let mut steps = Vec::new();
    let mut seen = HashSet::from([start]);
    let mut edge = start;
    while let Some(crossed) = face {
        let Some(next) = opposite(mesh, crossed, edge) else {
            break;
        };
        if next == start {
            steps.push((crossed, next));
            return (steps, true);
        }
        if !seen.insert(next) {
            break;
        }
        steps.push((crossed, next));
        face = across(mesh, next, crossed);
        edge = next;
    }
    (steps, false)
}
fn unique(ids: impl Iterator<Item = ComponentId>) -> Vec<ComponentId> {
    let mut seen = HashSet::new();
    ids.filter(|id| seen.insert(*id)).collect()
}

/// The edges that continue `edge` end to end, in order along the loop. Inside the surface it
/// goes through each vertex with four edges and four quads to the edge across; it stops at
/// borders and poles. From a border edge it follows the border instead, so one click takes the
/// outline of an opening.
pub fn edge_loop(mesh: &EditableMesh, edge: ComponentId) -> Vec<ComponentId> {
    let Some(&start) = mesh.prepared().edges.get(&edge) else {
        return vec![];
    };
    let edges = &mesh.data().edges;
    let mut around = HashMap::<ComponentId, Vec<usize>>::new();
    for (i, e) in edges.iter().enumerate() {
        for vertex in e.vertices {
            around.entry(vertex).or_default().push(i);
        }
    }
    let border = faces_of(mesh, start).len() == 1;
    let quads = |e: usize| {
        faces_of(mesh, e).len() == 2 && faces_of(mesh, e).iter().all(|&(f, _)| is_quad(mesh, f))
    };
    let step = |from: usize, vertex: ComponentId| -> Option<usize> {
        let at = &around[&vertex];
        let mut found = at.iter().copied().filter(|&other| {
            other != from
                && if border {
                    faces_of(mesh, other).len() == 1
                } else {
                    quads(other)
                        && faces_of(mesh, other)
                            .iter()
                            .all(|(f, _)| faces_of(mesh, from).iter().all(|(g, _)| f != g))
                }
        });
        let next = found.next()?;
        (found.next().is_none() && (border || (at.len() == 4 && quads(from)))).then_some(next)
    };
    let walk = |mut vertex: ComponentId| {
        let mut ids = Vec::new();
        let mut seen = HashSet::from([start]);
        let mut current = start;
        while let Some(next) = step(current, vertex) {
            if next == start {
                return (ids, true);
            }
            if !seen.insert(next) {
                break;
            }
            ids.push(edges[next].id);
            let ends = edges[next].vertices;
            vertex = if ends[0] == vertex { ends[1] } else { ends[0] };
            current = next;
        }
        (ids, false)
    };
    let (forward, closed) = walk(edges[start].vertices[1]);
    let mut back = if closed {
        vec![]
    } else {
        walk(edges[start].vertices[0]).0
    };
    back.reverse();
    unique(back.into_iter().chain([edge]).chain(forward))
}

/// The edges side by side with `edge` across a strip of quads, in order along the strip.
pub fn edge_ring(mesh: &EditableMesh, edge: ComponentId) -> Vec<ComponentId> {
    let Some(&start) = mesh.prepared().edges.get(&edge) else {
        return vec![];
    };
    let id = |&(_, e): &(usize, usize)| mesh.data().edges[e].id;
    let faces = faces_of(mesh, start);
    let (forward, closed) = strip(mesh, start, faces.first().map(|&(f, _)| f));
    let back = if closed {
        vec![]
    } else {
        strip(mesh, start, faces.get(1).map(|&(f, _)| f)).0
    };
    unique(
        back.iter()
            .rev()
            .map(id)
            .chain([edge])
            .chain(forward.iter().map(id)),
    )
}

/// The strip of quads that crosses `edge`, a side of `face`, in order along the strip. A face
/// that is not a quad is a strip of itself; an edge that is not its side gives nothing.
pub fn face_loop(mesh: &EditableMesh, face: ComponentId, edge: ComponentId) -> Vec<ComponentId> {
    let prepared = mesh.prepared();
    let (Some(&first), Some(&start)) = (prepared.faces.get(&face), prepared.edges.get(&edge))
    else {
        return vec![];
    };
    if !faces_of(mesh, start).iter().any(|&(f, _)| f == first) {
        return vec![];
    }
    let Some(far) = opposite(mesh, first, start) else {
        return vec![face];
    };
    let id = |&(f, _): &(usize, usize)| mesh.data().faces[f].id;
    let (forward, closed) = strip(mesh, start, across(mesh, start, first));
    let back = if closed {
        vec![]
    } else {
        strip(mesh, far, across(mesh, far, first)).0
    };
    unique(
        back.iter()
            .rev()
            .map(id)
            .chain([face])
            .chain(forward.iter().map(id)),
    )
}
