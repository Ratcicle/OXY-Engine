//! One mesh taking in others, each placed by a transform.
use super::{Corner, EditableMesh};
use glam::{Mat3, Mat4, Vec2, Vec3};
use std::collections::HashMap;

/// Where the image of a mesh went on a shared image: each UV times `scale`, plus `offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvPlace {
    pub offset: Vec2,
    pub scale: Vec2,
    /// Brings UVs outside the image to its border first, for a mesh that had no image: one
    /// colour all over, it shows the same wherever it samples.
    pub clamp: bool,
}
impl UvPlace {
    pub const SAME: Self = Self {
        offset: Vec2::ZERO,
        scale: Vec2::ONE,
        clamp: false,
    };
    pub fn of(&self, uv: [f32; 2]) -> [f32; 2] {
        let uv = if self.clamp {
            Vec2::from(uv).clamp(Vec2::ZERO, Vec2::ONE)
        } else {
            Vec2::from(uv)
        };
        (self.offset + uv * self.scale).to_array()
    }
}

/// A mesh to take in.
pub struct Part<'a> {
    pub mesh: &'a EditableMesh,
    /// From the part's coordinates to those of the mesh that takes it in.
    pub placement: Mat4,
    pub uv: UvPlace,
}

/// `base` with every component of `parts` added under new ids, each part where its placement
/// puts it. A placement that mirrors turns the faces around, so they still face outwards. The
/// light of each part is kept: its corner normals turn with it, and a part shaded another way
/// than `base` gets the normals it was showing written on its corners.
pub fn apply(
    base: &EditableMesh,
    base_uv: UvPlace,
    parts: &[Part],
) -> Result<EditableMesh, String> {
    let mut data = base.data().clone();
    if base_uv != UvPlace::SAME {
        for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
            corner.uv = base_uv.of(corner.uv);
        }
    }
    for part in parts {
        let linear = Mat3::from_mat4(part.placement);
        if !part.placement.is_finite() || linear.determinant().abs() < 1e-8 {
            return Err("A transformação de uma das peças não pode ser invertida.".into());
        }
        let mirrored = linear.determinant() < 0.;
        let normals = linear.inverse().transpose();
        let turned = |normal: Vec3| (normals * normal).normalize().to_array();
        let source = part.mesh.data();
        let keep_light = source.shading != data.shading;
        let mut ids = HashMap::with_capacity(source.vertices.len());
        for vertex in &source.vertices {
            let position = part.placement.transform_point3(Vec3::from(vertex.position));
            ids.insert(vertex.id, data.add_vertex(position)?);
        }
        for edge in &source.edges {
            let id = data.allocate_id()?;
            data.edges.push(super::Edge {
                id,
                vertices: edge.vertices.map(|vertex| ids[&vertex]),
            });
        }
        for (index, face) in source.faces.iter().enumerate() {
            let mut corners: Vec<Corner> = face
                .corners
                .iter()
                .map(|corner| Corner {
                    vertex: ids[&corner.vertex],
                    uv: part.uv.of(corner.uv),
                    normal: match corner.normal {
                        Some(normal) => Some(turned(Vec3::from(normal))),
                        None if keep_light => Some(turned(part.mesh.corner_normal(index, corner))),
                        None => None,
                    },
                })
                .collect();
            if mirrored {
                corners.reverse();
            }
            data.add_face(corners)?;
        }
    }
    EditableMesh::new(data)
}
