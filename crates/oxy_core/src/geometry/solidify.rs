//! Thickness for a surface: an offset copy facing the other way, and a wall on every border edge.
use super::{
    ComponentId as Id, Corner, EditableMesh,
    mirror::reversed,
    operations::Output,
    pair,
    selection::{Mode, Selection},
};
use glam::Vec3;
use std::collections::{HashMap, HashSet};

/// The step that takes a vertex one unit behind every face around it at once: each face then
/// keeps its plane, and the thickness is the same on all of them. An average of the normals
/// would leave corners thinner and bend the faces between them. `None` when the faces turn
/// their backs on one another.
fn even(normals: &[Vec3]) -> Option<Vec3> {
    // What the normals span: one, two or three directions.
    let mut axes = [Vec3::ZERO; 3];
    let mut count = 0;
    for normal in normals {
        let rest = axes[..count]
            .iter()
            .fold(*normal, |rest, axis| rest - *axis * axis.dot(rest));
        if count < 3 && rest.length() > 1e-3 {
            axes[count] = rest.normalize();
            count += 1;
        }
    }
    // Least squares of `normal · step = 1` within that span; the directions it lacks solve to 0.
    let mut matrix = glam::Mat3::ZERO;
    let mut sum = Vec3::ZERO;
    for normal in normals {
        let within = Vec3::new(
            normal.dot(axes[0]),
            normal.dot(axes[1]),
            normal.dot(axes[2]),
        );
        matrix += glam::Mat3::from_cols(within * within.x, within * within.y, within * within.z);
        sum += within;
    }
    for axis in count..3 {
        matrix.col_mut(axis)[axis] = 1.;
    }
    if matrix.determinant().abs() < 1e-9 {
        return None;
    }
    let solved = matrix.inverse() * sum;
    let step = axes[0] * solved.x + axes[1] * solved.y + axes[2] * solved.z;
    // A very sharp corner would throw its copy far away: four thicknesses at most.
    (step.is_finite() && normals.iter().all(|normal| normal.dot(step) > 0.1))
        .then(|| step.clamp_length_max(4.))
}

/// Thickens the selected faces or, in Object mode, the whole surface. Each vertex is offset
/// by the same distance from every face around it. A positive thickness grows inwards: the surface stays
/// and the copy goes behind it. A negative one grows outwards: the surface moves out, keeping
/// its painting on the outside, and the copy stays where the surface was. Either way the result
/// faces outwards. The copy and the walls need atlas space.
pub fn apply(mesh: &EditableMesh, selection: &Selection, thickness: f32) -> Result<Output, String> {
    if !thickness.is_finite() || thickness.abs() < 1e-6 {
        return Err("Escolha uma espessura diferente de zero.".into());
    }
    let prepared = mesh.prepared();
    let source = mesh.data();
    let chosen: HashSet<usize> = match selection.mode {
        Mode::Object => (0..source.faces.len()).collect(),
        Mode::Face => {
            let mut valid = selection.clone();
            valid.sanitize(mesh);
            if valid.ids.is_empty() || valid.ids != selection.ids {
                return Err("Selecione as faces que vão ganhar espessura.".into());
            }
            selection.ids.iter().map(|id| prepared.faces[id]).collect()
        }
        _ => {
            return Err(
                "Dar espessura requer faces selecionadas, ou o modo Objeto para a superfície inteira."
                    .into(),
            );
        }
    };
    if chosen.is_empty() {
        return Err("A malha não tem faces para ganhar espessura.".into());
    }
    let mut normals = HashMap::<Id, Vec<Vec3>>::new();
    let mut walls = Vec::new();
    // In face order, never in the order of the hash table.
    for face in (0..source.faces.len()).filter(|f| chosen.contains(f)) {
        let corners = &source.faces[face].corners;
        for (i, corner) in corners.iter().enumerate() {
            let around = normals.entry(corner.vertex).or_default();
            let normal = prepared.face_normals[face];
            // Faces in one plane say the same thing once.
            if !around.iter().any(|known| known.dot(normal) > 0.9999) {
                around.push(normal);
            }
            let next = corners[(i + 1) % corners.len()].vertex;
            let uses = &prepared.incident_faces[prepared.edge_pairs[&pair([corner.vertex, next])]];
            if uses.iter().filter(|(f, _)| chosen.contains(f)).count() == 1 {
                if uses.len() > 1 {
                    return Err("A seleção precisa terminar em bordas abertas: uma aresta do contorno ainda tem outra face, e a parede ficaria presa nela. Selecione a superfície inteira ou duplique as faces antes de dar espessura.".into());
                }
                walls.push([corner.vertex, next]);
            }
        }
    }
    let mut data = source.clone();
    let mut copies = HashMap::new();
    let mut positions = HashMap::new();
    let mut vertices: Vec<Id> = normals.keys().copied().collect();
    vertices.sort_unstable();
    for vertex in vertices {
        let Some(step) = even(&normals[&vertex]) else {
            return Err("Num vértice as faces selecionadas dão as costas umas às outras, e não há para onde dar espessura. Selecione só um lado da superfície.".into());
        };
        let surface = mesh.position(vertex).unwrap();
        let offset = step * thickness.abs();
        let copy = if thickness > 0. {
            data.add_vertex(surface - offset)?
        } else {
            data.vertices[prepared.vertices[&vertex]].position = (surface + offset).to_array();
            data.add_vertex(surface)?
        };
        copies.insert(vertex, copy);
        positions.insert(copy, Vec3::from(data.vertices.last().unwrap().position));
    }
    let mut new_faces = Vec::new();
    for face in (0..source.faces.len()).filter(|f| chosen.contains(f)) {
        for mut corners in reversed(mesh, face, |id| copies[&id], |id| positions[&id]) {
            for corner in &mut corners {
                corner.normal = None;
            }
            new_faces.push(data.add_face(corners)?);
        }
        if thickness < 0. {
            // The surface moved, and not all of it the same way.
            for corner in &mut data.faces[face].corners {
                corner.normal = None;
            }
        }
    }
    for [a, b] in walls {
        let corners = [b, a, copies[&a], copies[&b]]
            .into_iter()
            .zip([[0., 0.], [1., 0.], [1., 1.], [0., 1.]])
            .map(|(vertex, uv)| Corner {
                vertex,
                uv,
                normal: None,
            })
            .collect();
        new_faces.push(data.add_face(corners)?);
    }
    data.complete_edges()?;
    let mesh = EditableMesh::new(data).map_err(|e| format!("{e} Use uma espessura menor."))?;
    Ok(Output {
        mesh,
        selection: selection.clone(),
        new_faces,
    })
}
