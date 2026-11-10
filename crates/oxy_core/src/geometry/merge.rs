//! Welding vertices. A face keeps the corners it has left, each with its own UV, so nothing
//! needs new atlas space.
use super::{
    ComponentId as Id, Corner, EditableMesh, Face, MeshData,
    operations::Output,
    pair,
    selection::{Mode, Selection},
};
use glam::Vec3;
use std::collections::{HashMap, HashSet};

/// Where the welded vertex ends up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Center,
    First,
    Last,
    Point(Vec3),
}
pub struct Merge {
    pub output: Output,
    /// Vertices that no longer exist, for the editor to report.
    pub removed: usize,
}

pub fn apply(mesh: &EditableMesh, selection: &Selection, target: Target) -> Result<Merge, String> {
    let ids = selection.vertices(mesh);
    if ids.len() < 2 {
        return Err(
            "Selecione pelo menos dois vértices, ou uma aresta ou face, para mesclar.".into(),
        );
    }
    let position = |id: Id| mesh.position(id).unwrap();
    let last = ids[ids.len() - 1];
    let (kept, point) = match target {
        Target::Center => (
            ids[0],
            ids.iter().map(|&id| position(id)).sum::<Vec3>() / ids.len() as f32,
        ),
        Target::First => (ids[0], position(ids[0])),
        Target::Last => (last, position(last)),
        Target::Point(point) if point.is_finite() => (ids[0], point),
        Target::Point(_) => return Err("O ponto de destino da mescla é inválido.".into()),
    };
    let remap: HashMap<Id, Id> = ids
        .iter()
        .filter(|&&id| id != kept)
        .map(|&id| (id, kept))
        .collect();
    // A vertex that stays where it is leaves the shading of its other faces alone.
    let moved = (point != position(kept)).then_some((kept, point));
    let mesh = weld(mesh, &remap, &moved.into_iter().collect())?;
    Ok(Merge {
        output: Output {
            mesh,
            selection: Selection {
                mode: Mode::Vertex,
                ids: vec![kept],
                through: selection.through,
            },
            new_faces: vec![],
        },
        removed: remap.len(),
    })
}

/// Welds the vertices closer than `distance` to each other: those of the selection or, in Object
/// mode, all of them. Each group meets at its centre.
pub fn by_distance(
    mesh: &EditableMesh,
    selection: &Selection,
    distance: f32,
) -> Result<Merge, String> {
    if !distance.is_finite() || distance <= 0. {
        return Err("Use uma distância maior que zero para mesclar por distância.".into());
    }
    let whole = selection.mode == Mode::Object;
    let scope: HashSet<Id> = selection.vertices(mesh).into_iter().collect();
    if !whole && scope.len() < 2 {
        return Err("Selecione pelo menos dois vértices para mesclar por distância.".into());
    }
    // Document order, so the result does not depend on the order of the clicks.
    let points: Vec<(Id, Vec3)> = mesh
        .data()
        .vertices
        .iter()
        .filter(|v| whole || scope.contains(&v.id))
        .map(|v| (v.id, Vec3::from(v.position)))
        .collect();
    let min = points
        .iter()
        .fold(Vec3::splat(f32::INFINITY), |m, (_, p)| m.min(*p));
    let max = points
        .iter()
        .fold(Vec3::splat(f32::NEG_INFINITY), |m, (_, p)| m.max(*p));
    // A cell a little wider than the distance: neighbours are never more than one cell away,
    // whatever the rounding. Never so small that the grid outgrows its coordinates.
    let cell = (distance * 1.001).max((max - min).max_element() / 1024.);
    let key = |p: Vec3| ((p - min) / cell).floor().as_ivec3().to_array();
    let mut grid = HashMap::<[i32; 3], Vec<usize>>::new();
    for (i, (_, p)) in points.iter().enumerate() {
        grid.entry(key(*p)).or_default().push(i);
    }
    let mut taken = vec![false; points.len()];
    let mut remap = HashMap::new();
    let mut centers = HashMap::new();
    for (i, &(kept, p)) in points.iter().enumerate() {
        if std::mem::replace(&mut taken[i], true) {
            continue;
        }
        let [x, y, z] = key(p);
        let mut group = Vec::new();
        for cell in (-1..=1).flat_map(|dx| {
            (-1..=1).flat_map(move |dy| (-1..=1).map(move |dz| [x + dx, y + dy, z + dz]))
        }) {
            for &j in grid.get(&cell).into_iter().flatten() {
                if !taken[j] && points[j].1.distance(p) <= distance {
                    taken[j] = true;
                    group.push(j);
                }
            }
        }
        if group.is_empty() {
            continue;
        }
        group.sort_unstable();
        let sum = group.iter().map(|&j| points[j].1).sum::<Vec3>() + p;
        centers.insert(kept, sum / (group.len() + 1) as f32);
        remap.extend(group.into_iter().map(|j| (points[j].0, kept)));
    }
    let mut next = selection.clone();
    if remap.is_empty() {
        return Ok(Merge {
            output: Output {
                mesh: mesh.clone(),
                selection: next,
                new_faces: vec![],
            },
            removed: 0,
        });
    }
    let mesh = weld(mesh, &remap, &centers)?;
    if next.mode == Mode::Vertex {
        for id in &mut next.ids {
            *id = remap.get(id).copied().unwrap_or(*id);
        }
    }
    next.sanitize(&mesh);
    Ok(Merge {
        output: Output {
            mesh,
            selection: next,
            new_faces: vec![],
        },
        removed: remap.len(),
    })
}

/// Replaces each key of `remap` by its value and moves the kept vertices to `positions`.
fn weld(
    mesh: &EditableMesh,
    remap: &HashMap<Id, Id>,
    positions: &HashMap<Id, Vec3>,
) -> Result<EditableMesh, String> {
    let mut data = mesh.data().clone();
    let target = |id: Id| remap.get(&id).copied().unwrap_or(id);
    data.vertices.retain(|v| !remap.contains_key(&v.id));
    for vertex in &mut data.vertices {
        if let Some(position) = positions.get(&vertex.id) {
            vertex.position = position.to_array();
        }
    }
    let mut pairs = HashSet::new();
    data.edges.retain_mut(|e| {
        e.vertices = e.vertices.map(target);
        e.vertices[0] != e.vertices[1] && pairs.insert(pair(e.vertices))
    });
    let mut faces = Vec::with_capacity(data.faces.len());
    for face in std::mem::take(&mut data.faces) {
        if !face
            .corners
            .iter()
            .any(|c| remap.contains_key(&c.vertex) || positions.contains_key(&c.vertex))
        {
            faces.push(face);
            continue;
        }
        // An outline that now passes twice by a vertex is pinched there: each side of the pinch
        // goes on as a face of its own when it still has three corners.
        let mut open = Vec::<Corner>::new();
        let mut loops = Vec::new();
        for mut corner in face.corners {
            corner.vertex = target(corner.vertex);
            corner.normal = None;
            if let Some(at) = open.iter().position(|c| c.vertex == corner.vertex) {
                loops.push(open.split_off(at));
            }
            open.push(corner);
        }
        loops.push(open);
        let mut id = Some(face.id);
        for corners in loops.into_iter().filter(|l| l.len() >= 3) {
            let id = match id.take() {
                Some(id) => id,
                None => data.allocate_id()?,
            };
            faces.push(Face { id, corners });
        }
    }
    data.faces = faces;
    drop_redundant(&mut data)?;
    EditableMesh::new(data)
        .map_err(|e| format!("{e} Escolha outros vértices ou outro destino para a mescla."))
}

/// The outline of a face from its lowest vertex, forwards and backwards.
fn outlines(face: &Face) -> [Vec<Id>; 2] {
    let mut forward: Vec<Id> = face.corners.iter().map(|c| c.vertex).collect();
    let lowest = (0..forward.len()).min_by_key(|&i| forward[i]).unwrap();
    forward.rotate_left(lowest);
    let mut backward = forward.clone();
    backward[1..].reverse();
    [forward, backward]
}

/// A weld can leave two faces on the same vertices, which a mesh cannot hold. Copies facing the
/// same way are one face. Two facing opposite ways are the wall left between two volumes that
/// became one: both go, when their edges would carry more than two faces. Alone, such a pair is
/// a volume pressed flat, and nothing says which side should stay.
fn drop_redundant(data: &mut MeshData) -> Result<(), String> {
    let mut groups = HashMap::<Vec<Id>, Vec<usize>>::new();
    let mut keys = Vec::with_capacity(data.faces.len());
    for (i, face) in data.faces.iter().enumerate() {
        let mut key: Vec<Id> = face.corners.iter().map(|c| c.vertex).collect();
        key.sort_unstable();
        groups.entry(key.clone()).or_default().push(i);
        keys.push(key);
    }
    let mut dropped = HashSet::new();
    let mut walls = Vec::new();
    // In face order, so the same weld always gives the same answer.
    for (first, key) in keys.iter().enumerate() {
        let group = &groups[key];
        if group[0] != first || group.len() < 2 {
            continue;
        }
        let [forward, backward] = outlines(&data.faces[first]);
        let mut facing_back = None;
        for &i in &group[1..] {
            let outline = &outlines(&data.faces[i])[0];
            if *outline == forward {
                dropped.insert(i);
            } else if *outline != backward {
                return Err("A mescla deixaria duas faces diferentes sobre os mesmos vértices. Mescle menos vértices de cada vez ou exclua antes uma dessas faces.".into());
            } else if facing_back.is_some() {
                dropped.insert(i);
            } else {
                facing_back = Some(i);
            }
        }
        if let Some(back) = facing_back {
            walls.push([first, back]);
        }
    }
    let sides = |face: &Face| {
        let corners = &face.corners;
        (0..corners.len())
            .map(|i| pair([corners[i].vertex, corners[(i + 1) % corners.len()].vertex]))
            .collect::<Vec<_>>()
    };
    let count = |faces: &[Face], dropped: &HashSet<usize>| {
        let mut uses = HashMap::<[Id; 2], usize>::new();
        for (_, face) in faces
            .iter()
            .enumerate()
            .filter(|(i, _)| !dropped.contains(i))
        {
            for side in sides(face) {
                *uses.entry(side).or_default() += 1;
            }
        }
        uses
    };
    let uses = count(&data.faces, &dropped);
    for wall in walls {
        if !sides(&data.faces[wall[0]]).iter().any(|s| uses[s] > 2) {
            return Err("A mescla achataria um volume: sobrariam duas faces no mesmo lugar, de costas uma para a outra. Exclua uma delas antes de mesclar.".into());
        }
        dropped.extend(wall);
    }
    if count(&data.faces, &dropped).values().any(|&n| n > 2) {
        return Err("A mescla deixaria uma aresta com mais de duas faces. Mescle só vértices de bordas abertas ou exclua antes as faces que ficariam por dentro.".into());
    }
    let mut index = 0;
    data.faces.retain(|_| {
        index += 1;
        !dropped.contains(&(index - 1))
    });
    Ok(())
}
