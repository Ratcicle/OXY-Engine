//! Deterministic polygon primitives. Unit diameter/height; object dimensions stay external.
use super::{Corner, EditableMesh, MeshData, Shading};
use crate::document::{Entity, Primitive};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameters {
    pub latitude: u32,
    pub height_divisions: u32,
    pub plane_divisions: [u32; 2],
    /// Wall thickness divided by the outer radius; independent of object dimensions. On a torus,
    /// the thickness of its tube across the ring.
    pub wall_fraction: f32,
    /// Sides around the tube of a torus. Like the fields below, it stays out of the document
    /// while it is the default, so shapes saved before it existed keep their file.
    #[serde(
        default = "default_tube_segments",
        skip_serializing_if = "is_default_tube_segments"
    )]
    pub tube_segments: u32,
    /// How fine an icosphere is: 1 is the icosahedron, and each step more divides every side of
    /// its triangles in two.
    #[serde(
        default = "default_subdivisions",
        skip_serializing_if = "is_default_subdivisions"
    )]
    pub subdivisions: u32,
    /// Bevel width of a beveled cube divided by each of its sides, so the width stays even on a
    /// box whose sides differ.
    #[serde(default = "default_bevel", skip_serializing_if = "is_default_bevel")]
    pub bevel: [f32; 3],
    /// Segments across the bevel of a beveled cube: 1 is a flat chamfer, more round it.
    #[serde(
        default = "default_bevel_segments",
        skip_serializing_if = "is_default_bevel_segments"
    )]
    pub bevel_segments: u32,
}
const fn default_tube_segments() -> u32 {
    8
}
fn is_default_tube_segments(value: &u32) -> bool {
    *value == default_tube_segments()
}
const fn default_subdivisions() -> u32 {
    2
}
fn is_default_subdivisions(value: &u32) -> bool {
    *value == default_subdivisions()
}
const fn default_bevel() -> [f32; 3] {
    [0.1; 3]
}
fn is_default_bevel(value: &[f32; 3]) -> bool {
    *value == default_bevel()
}
const fn default_bevel_segments() -> u32 {
    1
}
fn is_default_bevel_segments(value: &u32) -> bool {
    *value == default_bevel_segments()
}
impl Default for Parameters {
    fn default() -> Self {
        Self {
            latitude: 8,
            height_divisions: 1,
            plane_divisions: [1, 1],
            wall_fraction: 0.25,
            tube_segments: default_tube_segments(),
            subdivisions: default_subdivisions(),
            bevel: default_bevel(),
            bevel_segments: default_bevel_segments(),
        }
    }
}
/// The finest icosphere: 5120 triangles.
pub const MAX_SUBDIVISIONS: u32 = 5;
pub const MAX_BEVEL_SEGMENTS: u32 = 16;
/// The sides a ready-made shape takes around it.
pub const SEGMENTS: std::ops::RangeInclusive<u32> = 3..=256;
impl Parameters {
    pub fn validate(&self) -> Result<(), String> {
        if !(2..=256).contains(&self.latitude)
            || !(1..=256).contains(&self.height_divisions)
            || self.plane_divisions.iter().any(|v| !(1..=256).contains(v))
            || !self.wall_fraction.is_finite()
            || !(0.001..=0.999).contains(&self.wall_fraction)
        {
            return Err("Use 2–256 divisões de latitude, 1–256 subdivisões e espessura positiva menor que o raio externo.".into());
        }
        if !(3..=256).contains(&self.tube_segments)
            || !(1..=MAX_SUBDIVISIONS).contains(&self.subdivisions)
            || !(1..=MAX_BEVEL_SEGMENTS).contains(&self.bevel_segments)
            || self
                .bevel
                .iter()
                .any(|v| !v.is_finite() || !(0.001..=0.499).contains(v))
        {
            return Err(format!(
                "Use 3–256 lados no tubo do toro, 1–{MAX_SUBDIVISIONS} subdivisões na icosfera e um chanfro de 1–{MAX_BEVEL_SEGMENTS} segmentos, mais estreito que a metade de cada lado do cubo."
            ));
        }
        Ok(())
    }
    /// What a new shape of this kind starts with.
    pub fn for_primitive(primitive: Primitive) -> Self {
        Self {
            // A ring whose tube is a quarter as thick as the ring is wide.
            wall_fraction: if primitive == Primitive::Torus {
                0.5
            } else {
                0.25
            },
            ..Default::default()
        }
    }
    pub fn for_entity(entity: &Entity) -> Self {
        let base = entity
            .primitive
            .map_or_else(Self::default, Self::for_primitive);
        entity.primitive_parameters.unwrap_or(Self {
            latitude: (entity.segments.clamp(3, 256) / 2).max(2),
            ..base
        })
    }
    /// Every value as bits, for a key that tells one generated topology from another.
    pub fn bits(&self) -> [u32; 11] {
        [
            self.latitude,
            self.height_divisions,
            self.plane_divisions[0],
            self.plane_divisions[1],
            self.wall_fraction.to_bits(),
            self.tube_segments,
            self.subdivisions,
            self.bevel[0].to_bits(),
            self.bevel[1].to_bits(),
            self.bevel[2].to_bits(),
            self.bevel_segments,
        ]
    }
    /// The parameters [`Self::bits`] was taken from.
    pub fn from_bits(bits: [u32; 11]) -> Self {
        Self {
            latitude: bits[0],
            height_divisions: bits[1],
            plane_divisions: [bits[2], bits[3]],
            wall_fraction: f32::from_bits(bits[4]),
            tube_segments: bits[5],
            subdivisions: bits[6],
            bevel: [
                f32::from_bits(bits[7]),
                f32::from_bits(bits[8]),
                f32::from_bits(bits[9]),
            ],
            bevel_segments: bits[10],
        }
    }
}
/// The sides a new shape of this kind starts with.
pub fn default_segments(primitive: Primitive) -> u32 {
    match primitive {
        Primitive::Pyramid => 4,
        Primitive::Sphere | Primitive::Circle | Primitive::Disc | Primitive::Torus => 16,
        _ => 8,
    }
}
/// The dimensions a new shape of this kind starts with: one unit each way, and a torus as tall
/// as its tube is thick, which makes the tube round.
pub fn default_dimensions(primitive: Primitive, parameters: Parameters) -> [f32; 3] {
    match primitive {
        Primitive::Torus => [1., parameters.wall_fraction * 0.5, 1.],
        _ => [1.; 3],
    }
}

pub fn generate(
    primitive: Primitive,
    segments: u32,
    parameters: Parameters,
) -> Result<EditableMesh, String> {
    if !SEGMENTS.contains(&segments) {
        return Err("Use de 3 a 256 lados.".into());
    }
    parameters.validate()?;
    let mut b = Builder::default();
    match primitive {
        Primitive::Cube => cube(&mut b)?,
        Primitive::Plane => grid(&mut b, parameters.plane_divisions, true)?,
        Primitive::Rectangle | Primitive::Sprite => grid(&mut b, [1, 1], false)?,
        Primitive::Circle => circle(&mut b, segments)?,
        Primitive::Sphere => sphere(&mut b, segments, parameters.latitude)?,
        Primitive::Cylinder | Primitive::Pyramid | Primitive::Cone | Primitive::Tube => {
            radial(&mut b, primitive, segments, parameters)?
        }
        Primitive::Torus => torus(&mut b, segments, parameters)?,
        Primitive::Disc => disc(&mut b, segments)?,
        Primitive::Icosphere => icosphere(&mut b, parameters.subdivisions)?,
        Primitive::BeveledCube => beveled_cube(&mut b, parameters)?,
    }
    b.data.complete_edges()?;
    EditableMesh::new(b.data)
}
pub fn for_entity(entity: &Entity) -> Result<EditableMesh, String> {
    generate(
        entity
            .primitive
            .ok_or("Este grupo não possui forma própria.")?,
        entity.segments.clamp(3, 256),
        Parameters::for_entity(entity),
    )
}
/// Converts unit primitive coordinates into authored local coordinates. Transform, hierarchy,
/// material, pivot, collider and clips are deliberately untouched.
pub fn convert(entity: &mut Entity) -> Result<(), String> {
    if entity.mesh.is_some() {
        return Ok(());
    }
    let unit = for_entity(entity)?;
    let mut data = unit.data().clone();
    let dimensions = Vec3::from(entity.dimensions);
    if !dimensions.is_finite() || dimensions.min_element() <= 0. {
        return Err("Dimensões inválidas; conversão cancelada.".into());
    }
    for vertex in &mut data.vertices {
        vertex.position = (Vec3::from(vertex.position) * dimensions).to_array();
    }
    for face in &mut data.faces {
        for corner in &mut face.corners {
            if let Some(normal) = corner.normal {
                corner.normal = Some((Vec3::from(normal) / dimensions).normalize().to_array());
            }
        }
    }
    let mesh = EditableMesh::new(data)?;
    entity.mesh = Some(mesh);
    entity.primitive = None;
    entity.primitive_parameters = None;
    entity.dimensions = [1.; 3];
    Ok(())
}
/// Writes a generated mesh: one normal for a face is flat lighting, one per corner is authored
/// smooth lighting.
#[derive(Default)]
pub(crate) struct Builder {
    pub(crate) data: MeshData,
}
impl Builder {
    pub(crate) fn vertex(&mut self, p: Vec3) -> Result<u32, String> {
        self.data.add_vertex(p)
    }
    pub(crate) fn face(
        &mut self,
        ids: &[u32],
        uvs: &[Vec2],
        normals: &[Vec3],
    ) -> Result<(), String> {
        self.data.add_face(
            ids.iter()
                .enumerate()
                .map(|(i, id)| Corner {
                    vertex: *id,
                    uv: uvs[i].to_array(),
                    normal: Some(normals[if normals.len() == 1 { 0 } else { i }].to_array()),
                })
                .collect(),
        )?;
        Ok(())
    }
}
fn cube(b: &mut Builder) -> Result<(), String> {
    let mut ids = Vec::new();
    for z in [-0.5, 0.5] {
        for y in [-0.5, 0.5] {
            for x in [-0.5, 0.5] {
                ids.push(b.vertex(Vec3::new(x, y, z))?);
            }
        }
    }
    for (fi, (indices, normal)) in [
        ([4, 5, 7, 6], Vec3::Z),
        ([5, 1, 3, 7], Vec3::X),
        ([1, 0, 2, 3], Vec3::NEG_Z),
        ([0, 4, 6, 2], Vec3::NEG_X),
        ([6, 7, 3, 2], Vec3::Y),
        ([0, 1, 5, 4], Vec3::NEG_Y),
    ]
    .into_iter()
    .enumerate()
    {
        let min = Vec2::new((fi % 3) as f32 / 3., (fi / 3) as f32 / 2.);
        let max = min + Vec2::new(1. / 3., 0.5);
        b.face(
            &indices.map(|i| ids[i]),
            &[Vec2::new(min.x, max.y), max, Vec2::new(max.x, min.y), min],
            &[normal],
        )?;
    }
    Ok(())
}
fn grid(b: &mut Builder, divisions: [u32; 2], horizontal: bool) -> Result<(), String> {
    let [columns, rows] = divisions;
    let mut ids = Vec::new();
    let mut uvs = Vec::new();
    for row in 0..=rows {
        for col in 0..=columns {
            let uv = Vec2::new(col as f32 / columns as f32, row as f32 / rows as f32);
            let p = if horizontal {
                Vec3::new(uv.x - 0.5, 0., uv.y - 0.5)
            } else {
                Vec3::new(uv.x - 0.5, 0.5 - uv.y, 0.)
            };
            ids.push(b.vertex(p)?);
            uvs.push(uv);
        }
    }
    for row in 0..rows {
        for col in 0..columns {
            let a = (row * (columns + 1) + col) as usize;
            let d = a + columns as usize + 1;
            let indices = [d, d + 1, a + 1, a];
            b.face(
                &indices.map(|i| ids[i]),
                &indices.map(|i| uvs[i]),
                &[if horizontal { Vec3::Y } else { Vec3::Z }],
            )?;
        }
    }
    Ok(())
}
fn circle(b: &mut Builder, segments: u32) -> Result<(), String> {
    let mut ids = Vec::new();
    let mut uv = Vec::new();
    for i in 0..segments {
        let angle = i as f32 / segments as f32 * TAU;
        let p = Vec3::new(angle.cos(), angle.sin(), 0.) * 0.5;
        ids.push(b.vertex(p)?);
        uv.push(Vec2::new(p.x + 0.5, 0.5 - p.y));
    }
    b.face(&ids, &uv, &[Vec3::Z])
}
fn sphere(b: &mut Builder, columns: u32, rows: u32) -> Result<(), String> {
    b.data.shading = Shading::Smooth;
    let top = b.vertex(Vec3::Y * 0.5)?;
    let bottom = b.vertex(Vec3::NEG_Y * 0.5)?;
    let mut rings = Vec::new();
    let mut normals = Vec::new();
    for row in 1..rows {
        let mut ring = Vec::new();
        let mut norm = Vec::new();
        for col in 0..columns {
            let latitude = row as f32 / rows as f32 * PI;
            let longitude = col as f32 / columns as f32 * TAU;
            let n = Vec3::new(
                latitude.sin() * longitude.sin(),
                latitude.cos(),
                latitude.sin() * longitude.cos(),
            );
            ring.push(b.vertex(n * 0.5)?);
            norm.push(n);
        }
        rings.push(ring);
        normals.push(norm);
    }
    let c = columns as usize;
    for col in 0..c {
        let next = (col + 1) % c;
        let u = col as f32 / columns as f32;
        let v = (col + 1) as f32 / columns as f32;
        b.face(
            &[top, rings[0][col], rings[0][next]],
            &[
                Vec2::new(v, 0.),
                Vec2::new(u, 1. / rows as f32),
                Vec2::new(v, 1. / rows as f32),
            ],
            &[Vec3::Y, normals[0][col], normals[0][next]],
        )?;
        for row in 0..rings.len() - 1 {
            let a = (row + 1) as f32 / rows as f32;
            let d = (row + 2) as f32 / rows as f32;
            b.face(
                &[
                    rings[row][next],
                    rings[row][col],
                    rings[row + 1][col],
                    rings[row + 1][next],
                ],
                &[
                    Vec2::new(v, a),
                    Vec2::new(u, a),
                    Vec2::new(u, d),
                    Vec2::new(v, d),
                ],
                &[
                    normals[row][next],
                    normals[row][col],
                    normals[row + 1][col],
                    normals[row + 1][next],
                ],
            )?;
        }
        let last = rings.len() - 1;
        b.face(
            &[rings[last][col], bottom, rings[last][next]],
            &[
                Vec2::new(u, 1. - 1. / rows as f32),
                Vec2::new(u, 1.),
                Vec2::new(v, 1. - 1. / rows as f32),
            ],
            &[normals[last][col], Vec3::NEG_Y, normals[last][next]],
        )?;
    }
    Ok(())
}
fn radial(
    b: &mut Builder,
    primitive: Primitive,
    columns: u32,
    p: Parameters,
) -> Result<(), String> {
    let pointed = matches!(primitive, Primitive::Cone | Primitive::Pyramid);
    let tube = primitive == Primitive::Tube;
    let rows = if primitive == Primitive::Pyramid {
        1
    } else {
        p.height_divisions
    };
    let c = columns as usize;
    let ring_normal = |i: usize| {
        let a = i as f32 / columns as f32 * TAU;
        Vec3::new(a.sin(), 0., a.cos())
    };
    let mut outer = Vec::new();
    let mut inner = Vec::new();
    for row in 0..=rows {
        let t = row as f32 / rows as f32;
        let radius = if pointed { t * 0.5 } else { 0.5 };
        if pointed && row == 0 {
            let apex = b.vertex(Vec3::Y * 0.5)?;
            outer.push(vec![apex; c]);
            continue;
        }
        let mut ring = Vec::new();
        let mut inside = Vec::new();
        for col in 0..c {
            let n = ring_normal(col);
            ring.push(b.vertex(n * radius + Vec3::Y * (0.5 - t))?);
            if tube {
                inside.push(b.vertex(n * (0.5 * (1. - p.wall_fraction)) + Vec3::Y * (0.5 - t))?);
            }
        }
        outer.push(ring);
        if tube {
            inner.push(inside);
        }
    }
    for row in 0..rows as usize {
        for col in 0..c {
            let next = (col + 1) % c;
            let u = col as f32 / columns as f32;
            let v = (col + 1) as f32 / columns as f32;
            let a = row as f32 / rows as f32 * 0.5;
            let d = (row + 1) as f32 / rows as f32 * 0.5;
            let n = |i| {
                if pointed {
                    (ring_normal(i) + Vec3::Y * 0.5).normalize()
                } else {
                    ring_normal(i)
                }
            };
            if pointed && row == 0 {
                let normal = (ring_normal(col) * 0.5 - Vec3::Y)
                    .cross(ring_normal(next) * 0.5 - Vec3::Y)
                    .normalize();
                let normals = if primitive == Primitive::Pyramid {
                    [normal; 3]
                } else {
                    [(n(col) + n(next)).normalize(), n(col), n(next)]
                };
                b.face(
                    &[outer[0][col], outer[1][col], outer[1][next]],
                    &[
                        Vec2::new((u + v) * 0.5, a),
                        Vec2::new(u, d),
                        Vec2::new(v, d),
                    ],
                    &normals,
                )?;
            } else {
                b.face(
                    &[
                        outer[row][next],
                        outer[row][col],
                        outer[row + 1][col],
                        outer[row + 1][next],
                    ],
                    &[
                        Vec2::new(v, a),
                        Vec2::new(u, a),
                        Vec2::new(u, d),
                        Vec2::new(v, d),
                    ],
                    &[n(next), n(col), n(col), n(next)],
                )?;
            }
            if tube {
                b.face(
                    &[
                        inner[row][col],
                        inner[row][next],
                        inner[row + 1][next],
                        inner[row + 1][col],
                    ],
                    &[
                        Vec2::new(u, 0.5 + a * 0.5),
                        Vec2::new(v, 0.5 + a * 0.5),
                        Vec2::new(v, 0.5 + d * 0.5),
                        Vec2::new(u, 0.5 + d * 0.5),
                    ],
                    &[-n(col), -n(next), -n(next), -n(col)],
                )?;
            }
        }
    }
    if tube {
        // The end rings are quads, leaving the hole genuinely open.
        for (row, normal, center) in [
            (0, Vec3::Y, Vec2::new(0.25, 0.875)),
            (rows as usize, Vec3::NEG_Y, Vec2::new(0.75, 0.875)),
        ] {
            for col in 0..c {
                let next = (col + 1) % c;
                let mut ids = [
                    outer[row][col],
                    outer[row][next],
                    inner[row][next],
                    inner[row][col],
                ];
                let uv = |i: usize, r: f32| {
                    let n = ring_normal(i);
                    center + Vec2::new(n.x * 0.24, n.z * 0.12) * r
                };
                let mut uvs = [
                    uv(col, 1.),
                    uv(next, 1.),
                    uv(next, 1. - p.wall_fraction),
                    uv(col, 1. - p.wall_fraction),
                ];
                if row > 0 {
                    ids.reverse();
                    uvs.reverse();
                }
                b.face(&ids, &uvs, &[normal])?;
            }
        }
    } else {
        for (row, sign, center_u) in [(0, 1., 0.25), (rows as usize, -1., 0.75)] {
            if pointed && row == 0 {
                continue;
            }
            let mut ids = outer[row].clone();
            let mut uvs: Vec<_> = (0..c)
                .map(|i| {
                    let n = ring_normal(i);
                    Vec2::new(center_u + n.x * 0.25, 0.75 + n.z * 0.25)
                })
                .collect();
            if sign < 0. {
                ids.reverse();
                uvs.reverse();
            }
            b.face(&ids, &uvs, &[Vec3::Y * sign])?;
        }
    }
    Ok(())
}
/// A flat disc on the ground plane, facing up: the 3D sibling of the 2D circle.
fn disc(b: &mut Builder, segments: u32) -> Result<(), String> {
    let mut ids = Vec::new();
    let mut uv = Vec::new();
    for i in 0..segments {
        let angle = i as f32 / segments as f32 * TAU;
        let p = Vec3::new(angle.sin(), 0., angle.cos()) * 0.5;
        ids.push(b.vertex(p)?);
        uv.push(Vec2::new(p.x + 0.5, p.z + 0.5));
    }
    b.face(&ids, &uv, &[Vec3::Y])
}
/// A ring around Y. It fills the unit box like every shape, so its tube is `wall_fraction` of
/// the outer radius across and the whole unit tall: the dimensions make it round.
fn torus(b: &mut Builder, columns: u32, p: Parameters) -> Result<(), String> {
    b.data.shading = Shading::Smooth;
    let (n, m) = (columns as usize, p.tube_segments as usize);
    let across = p.wall_fraction * 0.25;
    let center = 0.5 - across;
    let mut ids = Vec::with_capacity(n * m);
    let mut normals = Vec::with_capacity(n * m);
    for i in 0..n {
        let around = i as f32 / n as f32 * TAU;
        let out = Vec3::new(around.sin(), 0., around.cos());
        for j in 0..m {
            // The tube starts on the inside of the ring, where the seam of its image shows least.
            let turn = PI + j as f32 / m as f32 * TAU;
            ids.push(
                b.vertex(out * (center + across * turn.cos()) + Vec3::Y * (0.5 * turn.sin()))?,
            );
            normals.push((out * (turn.cos() / across) + Vec3::Y * (turn.sin() / 0.5)).normalize());
        }
    }
    for i in 0..n {
        for j in 0..m {
            let corners = [
                i * m + j,
                (i + 1) % n * m + j,
                (i + 1) % n * m + (j + 1) % m,
                i * m + (j + 1) % m,
            ];
            let u = [i as f32 / n as f32, (i + 1) as f32 / n as f32];
            let v = [1. - j as f32 / m as f32, 1. - (j + 1) as f32 / m as f32];
            b.face(
                &corners.map(|c| ids[c]),
                &[
                    Vec2::new(u[0], v[0]),
                    Vec2::new(u[1], v[0]),
                    Vec2::new(u[1], v[1]),
                    Vec2::new(u[0], v[1]),
                ],
                &corners.map(|c| normals[c]),
            )?;
        }
    }
    Ok(())
}
/// A sphere of triangles all alike, from an icosahedron whose sides are divided in two
/// `subdivisions` - 1 times. The icosahedron stands on an edge: the shape mirrors across the
/// three planes of its axes and, once divided, has a vertex at the end of each axis.
fn icosphere(b: &mut Builder, subdivisions: u32) -> Result<(), String> {
    b.data.shading = Shading::Smooth;
    let golden = (1. + 5f32.sqrt()) * 0.5;
    let mut base = Vec::with_capacity(12);
    for a in [1., -1.] {
        for g in [golden, -golden] {
            base.extend([
                Vec3::new(0., a, g),
                Vec3::new(a, g, 0.),
                Vec3::new(g, 0., a),
            ]);
        }
    }
    let adjacent = |a: usize, b: usize| a != b && (base[a].distance(base[b]) - 2.).abs() < 1e-3;
    let neighbors = |a: usize| (0..12).filter(move |&b| adjacent(a, b));
    // The net of the image hangs from the vertex at the top front and ends at its opposite.
    let top = 0;
    let bottom = (0..12)
        .find(|&i| base[i].distance(-base[top]) < 1e-3)
        .ok_or("Icosaedro inválido.")?;
    let side = Vec3::X;
    let up = base[top].normalize().cross(side);
    let mut upper: Vec<usize> = neighbors(top).collect();
    // Counter-clockwise seen from outside, so the image reads left to right on the surface.
    let angle = |i: usize| base[i].dot(up).atan2(base[i].dot(side));
    upper.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));
    let mut lower = Vec::with_capacity(5);
    for i in 0..5 {
        let (a, b) = (upper[i], upper[(i + 1) % 5]);
        lower.push(
            neighbors(a)
                .find(|&c| c != top && adjacent(b, c))
                .ok_or("Icosaedro inválido.")?,
        );
    }
    // Twenty triangles in three rows, five and a half triangles wide.
    let net = |x: f32, row: f32| Vec2::new(x / 5.5, row / 3.);
    let mut faces = Vec::with_capacity(20);
    for i in 0..5 {
        let x = i as f32;
        let (a, b) = (upper[i], upper[(i + 1) % 5]);
        let (c, d) = (lower[i], lower[(i + 1) % 5]);
        faces.push(([top, a, b], [net(x + 0.5, 0.), net(x, 1.), net(x + 1., 1.)]));
        faces.push(([a, c, b], [net(x, 1.), net(x + 0.5, 2.), net(x + 1., 1.)]));
        faces.push((
            [c, d, b],
            [net(x + 0.5, 2.), net(x + 1.5, 2.), net(x + 1., 1.)],
        ));
        faces.push((
            [bottom, d, c],
            [net(x + 1., 3.), net(x + 1.5, 2.), net(x + 0.5, 2.)],
        ));
    }
    let steps = 1usize << (subdivisions - 1);
    let mut shared: HashMap<[(usize, usize); 3], (u32, Vec3)> = HashMap::new();
    for (mut corners, mut uvs) in faces {
        let [a, b0, c] = corners.map(|i| base[i]);
        if (b0 - a).cross(c - a).dot(a + b0 + c) < 0. {
            corners.swap(1, 2);
            uvs.swap(1, 2);
        }
        // A point of the face is so many steps towards its second and third corners.
        let mut point =
            |b: &mut Builder, i: usize, j: usize| -> Result<(u32, Vec3, Vec2), String> {
                let weights = [steps - i - j, i, j];
                let mut key = [(usize::MAX, 0); 3];
                for (slot, (corner, weight)) in key.iter_mut().zip(corners.iter().zip(weights)) {
                    if weight > 0 {
                        *slot = (*corner, weight);
                    }
                }
                key.sort_unstable();
                let mix = |k: usize| weights[k] as f32 / steps as f32;
                let uv = uvs[0] * mix(0) + uvs[1] * mix(1) + uvs[2] * mix(2);
                if let Some(&(id, normal)) = shared.get(&key) {
                    return Ok((id, normal, uv));
                }
                // Summed in the order of the key, a vertex two faces share comes out the same.
                let normal = key
                    .iter()
                    .filter(|(_, weight)| *weight > 0)
                    .map(|&(corner, weight)| base[corner] * weight as f32)
                    .sum::<Vec3>()
                    .normalize();
                let id = b.vertex(normal * 0.5)?;
                shared.insert(key, (id, normal));
                Ok((id, normal, uv))
            };
        for i in 0..steps {
            for j in 0..steps - i {
                let mut triangles = vec![[(i, j), (i + 1, j), (i, j + 1)]];
                if i + j + 1 < steps {
                    triangles.push([(i + 1, j), (i + 1, j + 1), (i, j + 1)]);
                }
                for triangle in triangles {
                    let mut ids = [0; 3];
                    let mut normals = [Vec3::ZERO; 3];
                    let mut uv = [Vec2::ZERO; 3];
                    for (k, (i, j)) in triangle.into_iter().enumerate() {
                        (ids[k], normals[k], uv[k]) = point(b, i, j)?;
                    }
                    b.face(&ids, &uv, &normals)?;
                }
            }
        }
    }
    Ok(())
}
/// A box whose edges and corners are cut back by `bevel`, a part of each side: six flat faces,
/// a strip along each edge and a patch at each corner, `bevel_segments` across. One segment is
/// a flat chamfer; more follow a quarter of a circle and are lit as a round surface.
fn beveled_cube(b: &mut Builder, p: Parameters) -> Result<(), String> {
    let s = p.bevel_segments as usize;
    let bevel = Vec3::from(p.bevel);
    let sign = |corner: usize| {
        Vec3::new(
            if corner & 1 == 0 { -1. } else { 1. },
            if corner & 2 == 0 { -1. } else { 1. },
            if corner & 4 == 0 { -1. } else { 1. },
        )
    };
    // Sine and cosine of `step` of `of` parts of a quarter turn, exact at both ends.
    let quarter = |step: usize, of: usize| {
        if step == 0 {
            (0., 1.)
        } else if step == of {
            (1., 0.)
        } else {
            (FRAC_PI_2 * step as f32 / of as f32).sin_cos()
        }
    };
    // Each corner is an eighth of a sphere in rows from the Y direction down to the arc that
    // joins X to Z. Every vertex of the shape belongs to one of the eight.
    let at = |row: usize, column: usize| row * (row + 1) / 2 + column;
    let mut ids = vec![Vec::new(); 8];
    let mut points = HashMap::new();
    let mut round = HashMap::new();
    for (corner, ids) in ids.iter_mut().enumerate() {
        for row in 0..=s {
            for column in 0..=row {
                let (down, level) = quarter(row, s);
                let (turn_sin, turn_cos) = quarter(column, row.max(1));
                let direction = Vec3::new(down * turn_cos, level, down * turn_sin);
                // Written from the outer face inwards, so a face lies at exactly half a unit.
                let position = sign(corner) * (Vec3::splat(0.5) - bevel * (Vec3::ONE - direction));
                let id = b.vertex(position)?;
                ids.push(id);
                points.insert(id, position);
                round.insert(id, (sign(corner) * direction / bevel).normalize());
            }
        }
    }
    // The shape is convex around the origin, which tells the outside of any face. `middle` is
    // the middle of the face's part of the image, across.
    let add = |b: &mut Builder, mut ids: Vec<u32>, mut uvs: Vec<Vec2>, flat: bool, middle: f32| {
        let corners: Vec<Vec3> = ids.iter().map(|id| points[id]).collect();
        let mut normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalize();
        if normal.dot(corners.iter().sum::<Vec3>()) < 0. {
            ids.reverse();
            uvs.reverse();
            normal = -normal;
        }
        // The image reads on the surface as it is drawn, never mirrored, as on the other shapes.
        if (uvs[1] - uvs[0]).perp_dot(uvs[2] - uvs[0]) > 0. {
            for uv in &mut uvs {
                uv.x = 2. * middle - uv.x;
            }
        }
        if flat {
            b.face(&ids, &uvs, &[normal])
        } else {
            let normals: Vec<Vec3> = ids.iter().map(|id| round[id]).collect();
            b.face(&ids, &uvs, &normals)
        }
    };
    // The faces go where the cube has them on its image, in the upper three quarters of it:
    // the axis each one faces, the axis that reads left to right and the one that reads up.
    let faces: [(usize, f32, usize, f32, usize, f32); 6] = [
        (2, 1., 0, 1., 1, 1.),
        (0, 1., 2, -1., 1, 1.),
        (2, -1., 0, -1., 1, 1.),
        (0, -1., 2, 1., 1, 1.),
        (1, 1., 0, 1., 2, -1.),
        (1, -1., 0, 1., 2, 1.),
    ];
    let axis_vertex = |axis: usize| match axis {
        0 => at(s, 0),
        1 => at(0, 0),
        _ => at(s, s),
    };
    for (index, (axis, out, right, right_sign, up, up_sign)) in faces.into_iter().enumerate() {
        let min = Vec2::new((index % 3) as f32 / 3., (index / 3) as f32 * 0.375);
        let max = min + Vec2::new(1. / 3., 0.375);
        let mut face = Vec::with_capacity(4);
        for (across, along) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            let mut corner = 0;
            for (axis, value) in [
                (axis, out),
                (right, across * right_sign),
                (up, along * up_sign),
            ] {
                if value > 0. {
                    corner |= 1 << axis;
                }
            }
            face.push(ids[corner][axis_vertex(axis)]);
        }
        let uvs = vec![Vec2::new(min.x, max.y), max, Vec2::new(max.x, min.y), min];
        add(b, face, uvs, true, (min.x + max.x) * 0.5)?;
    }
    // The strips along the twelve edges share a row of the image, the corners the last one.
    let mut edge = 0;
    for axis in 0..3 {
        let arc = |step: usize| match axis {
            0 => at(step, step),
            1 => at(s, step),
            _ => at(step, 0),
        };
        let (first, second) = ((axis + 1) % 3, (axis + 2) % 3);
        for others in 0..4 {
            let low = ((others & 1) << first) | ((others >> 1) << second);
            let high = low | (1 << axis);
            let left = edge as f32 / 12.;
            for step in 0..s {
                let u = [
                    left + step as f32 / s as f32 / 12.,
                    left + (step + 1) as f32 / s as f32 / 12.,
                ];
                add(
                    b,
                    vec![
                        ids[low][arc(step)],
                        ids[low][arc(step + 1)],
                        ids[high][arc(step + 1)],
                        ids[high][arc(step)],
                    ],
                    vec![
                        Vec2::new(u[0], 0.75),
                        Vec2::new(u[1], 0.75),
                        Vec2::new(u[1], 0.875),
                        Vec2::new(u[0], 0.875),
                    ],
                    s == 1,
                    left + 1. / 24.,
                )?;
            }
            edge += 1;
        }
    }
    for (corner, ids) in ids.iter().enumerate() {
        let uv = |row: usize, column: usize| {
            let x = (column as f32 + (s - row) as f32 * 0.5) / s as f32;
            Vec2::new(
                (corner as f32 + x) / 8.,
                0.875 + row as f32 / s as f32 * 0.125,
            )
        };
        for row in 0..s {
            for column in 0..=row {
                let mut triangles = vec![[(row, column), (row + 1, column), (row + 1, column + 1)]];
                if column < row {
                    triangles.push([(row, column), (row + 1, column + 1), (row, column + 1)]);
                }
                for triangle in triangles {
                    add(
                        b,
                        triangle.iter().map(|&(r, c)| ids[at(r, c)]).collect(),
                        triangle.iter().map(|&(r, c)| uv(r, c)).collect(),
                        s == 1,
                        (corner as f32 + 0.5) / 8.,
                    )?;
                }
            }
        }
    }
    Ok(())
}
