//! Dissolving takes edges or vertices out of the surface: the faces around them become one
//! polygon, which keeps the corners, UVs and identity of the faces it came from.
use super::{
    ComponentId as Id, Corner, EditableMesh, MeshData,
    operations::Output,
    pair,
    selection::{Mode, Selection},
    triangulate,
};
use glam::{Vec2, Vec3};
use std::collections::{HashMap, HashSet};

const JUNCTION: &str = "Só dá para dissolver um vértice cercado de faces ou no meio de uma borda. Este fica numa ponta ou num encontro de bordas; use Excluir.";
const FLATTENS: &str = "Tirar este vértice deixaria uma face com menos de três cantos. Use Excluir ou mescle o vértice com um vizinho.";

/// Edges: joins the faces of each selected edge, then takes out the points left in the middle of
/// a straight side. Vertices: takes each one out, joining the faces around it. Faces: joins the
/// selected faces that share an edge.
pub fn apply(mesh: &EditableMesh, selection: &Selection) -> Result<Output, String> {
    let prepared = mesh.prepared();
    let source = mesh.data();
    if selection.mode == Mode::Object {
        return Err("Dissolver requer o modo Aresta, Vértice ou Face.".into());
    }
    let mut valid = selection.clone();
    valid.sanitize(mesh);
    if valid.ids.is_empty() || valid.ids != selection.ids {
        return Err("Selecione arestas, vértices ou faces existentes para dissolver.".into());
    }
    let ids: HashSet<Id> = selection.ids.iter().copied().collect();
    let between_faces = |edge: usize| prepared.incident_faces[edge].len() == 2;
    let mut gone = Vec::new();
    match selection.mode {
        Mode::Object => {}
        Mode::Edge => {
            for id in &selection.ids {
                let edge = prepared.edges[id];
                if !between_faces(edge) {
                    return Err("Só dá para dissolver arestas que ficam entre duas faces. Uma aresta de borda ou solta sai com Excluir.".into());
                }
                gone.push(edge);
            }
        }
        Mode::Vertex => {
            let mut valence = HashMap::<Id, usize>::new();
            for vertex in source.edges.iter().flat_map(|e| e.vertices) {
                *valence.entry(vertex).or_default() += 1;
            }
            // A vertex with two edges only sits on a side: it comes out without joining faces.
            gone.extend((0..source.edges.len()).filter(|&i| {
                between_faces(i)
                    && source.edges[i]
                        .vertices
                        .iter()
                        .any(|v| ids.contains(v) && valence[v] > 2)
            }));
        }
        Mode::Face => {
            gone.extend((0..source.edges.len()).filter(|&i| {
                between_faces(i)
                    && prepared.incident_faces[i]
                        .iter()
                        .all(|&(f, _)| ids.contains(&source.faces[f].id))
            }));
            if gone.is_empty() {
                return Err(
                    "Selecione faces vizinhas: dissolver une as faces que dividem uma aresta."
                        .into(),
                );
            }
        }
    }

    // Faces joined by a dissolved edge form a group, named by its first face.
    let mut group: Vec<usize> = (0..source.faces.len()).collect();
    fn root(group: &mut [usize], mut face: usize) -> usize {
        while group[face] != face {
            group[face] = group[group[face]];
            face = group[face];
        }
        face
    }
    for &edge in &gone {
        let uses = &prepared.incident_faces[edge];
        let (a, b) = (root(&mut group, uses[0].0), root(&mut group, uses[1].0));
        group[a.max(b)] = a.min(b);
    }
    let group: Vec<usize> = (0..group.len()).map(|i| root(&mut group, i)).collect();
    let mut members = vec![Vec::new(); group.len()];
    for (face, &first) in group.iter().enumerate() {
        members[first].push(face);
    }

    let mut data = source.clone();
    let mut absorbed = HashSet::new();
    let mut joined = Vec::new();
    let mut new_faces = Vec::new();
    for members in members.iter().filter(|m| m.len() > 1) {
        let (corners, keeps_painting) = join(mesh, members, &group, &mut absorbed)?;
        let face = &mut data.faces[members[0]];
        face.corners = corners;
        joined.push(face.id);
        if !keeps_painting {
            new_faces.push(face.id);
        }
    }
    let mut index = 0;
    data.faces.retain(|_| {
        index += 1;
        group[index - 1] == index - 1
    });

    let mut work = Work::new(mesh, data, absorbed, &new_faces);
    let ends: HashSet<Id> = work
        .dead
        .iter()
        .flat_map(|&edge| source.edges[edge].vertices)
        .collect();
    // In document order, so the same selection always leaves the same mesh.
    for vertex in source.vertices.iter().filter(|v| ends.contains(&v.id)) {
        if !work.around.contains_key(&vertex.id) {
            work.removed.insert(vertex.id);
        } else if selection.mode != Mode::Vertex {
            work.take(vertex.id, false)?;
        }
    }
    if selection.mode == Mode::Vertex {
        for &vertex in &selection.ids {
            if !work.removed.contains(&vertex) {
                work.take(vertex, true)?;
            }
        }
    }
    let Work {
        mut data,
        dead,
        removed,
        ..
    } = work;
    let mut index = 0;
    data.edges.retain(|_| {
        index += 1;
        !dead.contains(&(index - 1))
    });
    data.vertices.retain(|v| !removed.contains(&v.id));
    let mesh = EditableMesh::new(data)
        .map_err(|e| format!("{e} Escolha outras arestas, vértices ou faces para dissolver."))?;
    Ok(Output {
        mesh,
        selection: Selection {
            mode: selection.mode,
            ids: if selection.mode == Mode::Face {
                joined
            } else {
                vec![]
            },
            through: selection.through,
        },
        new_faces,
    })
}

fn same_uv(a: &Corner, b: &Corner) -> bool {
    Vec2::from(a.uv).distance(Vec2::from(b.uv)) <= 1e-5
}
fn same_normal(a: &Corner, b: &Corner) -> bool {
    match (a.normal, b.normal) {
        (Some(a), Some(b)) => Vec3::from(a).distance(b.into()) <= 1e-4,
        (None, None) => true,
        _ => false,
    }
}

/// The outline around the faces `members`, without the edges between them, which go to
/// `absorbed`: any edge left between two joined faces would lie inside the polygon.
///
/// Also says whether the polygon keeps its painting. It does when the faces were already one
/// piece on the atlas: the UVs agree at both ends of every edge taken out and all the faces lie
/// the same way up there, so the outline surrounds on the atlas exactly what the faces covered.
/// Otherwise the faces were separate islands (or one mirrored over the other), no outline holds
/// both paintings, and the polygon needs space of its own.
fn join(
    mesh: &EditableMesh,
    members: &[usize],
    group: &[usize],
    absorbed: &mut HashSet<usize>,
) -> Result<(Vec<Corner>, bool), String> {
    const PINCHED: &str = "As faces unidas se tocariam num vértice, sem formar um contorno único. Dissolva menos arestas de cada vez.";
    let prepared = mesh.prepared();
    let faces = &mesh.data().faces;
    let mut next = HashMap::<Id, (Id, Corner)>::new();
    let mut start = None;
    let mut continuous = true;
    let mut smooth = true;
    let mut way_up = 0.;
    for &face in members {
        let corners = &faces[face].corners;
        let cycle = |i: usize| &corners[i % corners.len()];
        let area: f32 = (0..corners.len())
            .map(|i| Vec2::from(cycle(i).uv).perp_dot(Vec2::from(cycle(i + 1).uv)))
            .sum();
        continuous &= area.abs() > 1e-12 && area * way_up >= 0.;
        way_up = area;
        for (i, corner) in corners.iter().enumerate() {
            let to = cycle(i + 1);
            let edge = prepared.edge_pairs[&pair([corner.vertex, to.vertex])];
            let uses = &prepared.incident_faces[edge];
            if uses.len() == 2 && group[uses[0].0] == group[uses[1].0] {
                if absorbed.insert(edge) {
                    let (a, b) = (&faces[uses[0].0].corners, &faces[uses[1].0].corners);
                    let (a0, a1) = (&a[uses[0].1], &a[(uses[0].1 + 1) % a.len()]);
                    let (b0, b1) = (&b[uses[1].1], &b[(uses[1].1 + 1) % b.len()]);
                    if a0.vertex == b0.vertex {
                        return Err("As faces a unir estão viradas para lados opostos. Inverta a orientação de uma delas antes de dissolver.".into());
                    }
                    continuous &= same_uv(a0, b1) && same_uv(a1, b0);
                    smooth &= same_normal(a0, b1) && same_normal(a1, b0);
                }
                continue;
            }
            if next
                .insert(corner.vertex, (to.vertex, corner.clone()))
                .is_some()
            {
                return Err(PINCHED.into());
            }
            start.get_or_insert(corner.vertex);
        }
    }
    let Some(start) = start else {
        return Err("Dissolver tudo isto não deixaria contorno para a face: a seleção fecha uma peça inteira. Selecione menos arestas.".into());
    };
    let mut corners = Vec::with_capacity(next.len());
    let mut at = start;
    loop {
        let Some((to, corner)) = next.remove(&at) else {
            return Err(PINCHED.into());
        };
        corners.push(corner);
        at = to;
        if at == start {
            break;
        }
    }
    if !next.is_empty() {
        return Err("A face unida ficaria com um buraco no meio. Dissolva também o que está dentro do contorno ou selecione menos arestas.".into());
    }
    // Across a hard edge the kept normals would shade the new face as if it were still bent.
    if !smooth {
        for corner in &mut corners {
            corner.normal = None;
        }
    }
    Ok((keep_shape(mesh, members, corners), continuous))
}

/// A polygon that is not flat bends along lines set by where its corner list starts. Starts it
/// where most of its triangles stay on one of the faces it came from: taking an edge out then
/// leaves the surface, and the painting on it, where they were whenever a start allows it.
fn keep_shape(mesh: &EditableMesh, members: &[usize], mut corners: Vec<Corner>) -> Vec<Corner> {
    let count = corners.len();
    let mut sources = HashMap::<Id, Vec<usize>>::new();
    for &face in members {
        for corner in &mesh.data().faces[face].corners {
            sources.entry(corner.vertex).or_default().push(face);
        }
    }
    let on_a_source = |[a, b, c]: [Id; 3]| {
        sources[&a]
            .iter()
            .any(|face| sources[&b].contains(face) && sources[&c].contains(face))
    };
    // Each start costs a triangulation: a huge outline tries only its first few.
    let tries = count.min((2_000_000 / (count * count)).max(1));
    let mut best = (0, 0);
    for start in 0..tries {
        let ids: Vec<Id> = (0..count)
            .map(|i| corners[(start + i) % count].vertex)
            .collect();
        let points: Vec<Vec3> = ids.iter().map(|&id| mesh.position(id).unwrap()).collect();
        let Ok(found) = triangulate::polygon(&points, &ids) else {
            continue;
        };
        if !found.folded {
            return corners;
        }
        let kept = found
            .triangles
            .iter()
            .filter(|triangle| on_a_source(triangle.map(|i| ids[i])))
            .count();
        if kept > best.0 {
            best = (kept, start);
        }
        if kept == count - 2 {
            break;
        }
    }
    corners.rotate_left(best.1);
    corners
}

struct Work<'a> {
    mesh: &'a EditableMesh,
    data: MeshData,
    /// Edges that left `data`, by index: the indices stay those of the source until the end.
    dead: HashSet<usize>,
    removed: HashSet<Id>,
    /// The live edges at each vertex.
    around: HashMap<Id, Vec<usize>>,
    pairs: HashSet<[Id; 2]>,
    faces_at: HashMap<Id, Vec<usize>>,
    /// Faces that get new UVs anyway.
    remapped: HashSet<Id>,
}
impl<'a> Work<'a> {
    fn new(mesh: &'a EditableMesh, data: MeshData, dead: HashSet<usize>, remapped: &[Id]) -> Self {
        let mut around = HashMap::<Id, Vec<usize>>::new();
        let mut pairs = HashSet::new();
        for (i, edge) in data.edges.iter().enumerate() {
            if !dead.contains(&i) {
                pairs.insert(pair(edge.vertices));
                for vertex in edge.vertices {
                    around.entry(vertex).or_default().push(i);
                }
            }
        }
        let mut faces_at = HashMap::<Id, Vec<usize>>::new();
        for (i, face) in data.faces.iter().enumerate() {
            for corner in &face.corners {
                faces_at.entry(corner.vertex).or_default().push(i);
            }
        }
        Self {
            mesh,
            data,
            dead,
            removed: HashSet::new(),
            around,
            pairs,
            faces_at,
            remapped: remapped.iter().copied().collect(),
        }
    }
    /// Takes `vertex` out of the side it sits on, making one edge of its two. Unless `forced`,
    /// only where nothing changes: the side is straight and so is its line on the atlas, so the
    /// faces show the same pixels as before.
    fn take(&mut self, vertex: Id, forced: bool) -> Result<(), String> {
        let edges = self.around.get(&vertex).cloned().unwrap_or_default();
        let faces = self.faces_at.get(&vertex).cloned().unwrap_or_default();
        if edges.is_empty() && faces.is_empty() {
            self.removed.insert(vertex);
            return Ok(());
        }
        let refuse = |message: &str| -> Result<(), String> {
            if forced { Err(message.into()) } else { Ok(()) }
        };
        let &[first, second] = edges.as_slice() else {
            return refuse(JUNCTION);
        };
        let other = |edge: usize| {
            let [a, b] = self.data.edges[edge].vertices;
            if a == vertex { b } else { a }
        };
        let (a, b) = (other(first), other(second));
        if self.pairs.contains(&pair([a, b]))
            || faces.iter().any(|&f| self.data.faces[f].corners.len() < 4)
        {
            return refuse(FLATTENS);
        }
        let unchanged = self.straight(vertex, a, b) && self.straight_on_atlas(vertex, &faces);
        if !forced && !unchanged {
            return Ok(());
        }
        for &face in &faces {
            let corners = &mut self.data.faces[face].corners;
            corners.retain(|c| c.vertex != vertex);
            if forced {
                for corner in corners {
                    corner.normal = None;
                }
            }
        }
        self.pairs.remove(&pair([vertex, a]));
        self.pairs.remove(&pair([vertex, b]));
        self.pairs.insert(pair([a, b]));
        self.data.edges[first].vertices = [a, b];
        self.dead.insert(second);
        self.around.remove(&vertex);
        for edge in self.around.get_mut(&b).into_iter().flatten() {
            if *edge == second {
                *edge = first;
            }
        }
        self.removed.insert(vertex);
        Ok(())
    }
    fn straight(&self, vertex: Id, a: Id, b: Id) -> bool {
        let position = |id| self.mesh.position(id).unwrap();
        let (before, after) = (
            position(vertex) - position(a),
            position(b) - position(vertex),
        );
        before.dot(after) > 0.
            && before.cross(after).length() <= 1e-4 * before.length() * after.length()
    }
    fn straight_on_atlas(&self, vertex: Id, faces: &[usize]) -> bool {
        let position = |id| self.mesh.position(id).unwrap();
        faces.iter().all(|&face| {
            let face = &self.data.faces[face];
            let corners = &face.corners;
            let Some(i) = corners.iter().position(|c| c.vertex == vertex) else {
                return true;
            };
            let (before, after) = (
                &corners[(i + corners.len() - 1) % corners.len()],
                &corners[(i + 1) % corners.len()],
            );
            let (from, to) = (
                position(vertex).distance(position(before.vertex)),
                position(after.vertex).distance(position(vertex)),
            );
            let expected = Vec2::from(before.uv).lerp(Vec2::from(after.uv), from / (from + to));
            self.remapped.contains(&face.id) || expected.distance(Vec2::from(corners[i].uv)) <= 1e-4
        })
    }
}
