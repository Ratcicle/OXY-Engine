//! Predictable, editable primitive meshes. Unit dimensions, +Y up, right handed.
//! Texture coordinates use a top-left image origin (V grows down).
use glam::{Vec2, Vec3};
use oxy_core::document::{Entity, Primitive};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
};

/// Only topology belongs in this key. Dimensions, pivots and materials remain per object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MeshKey {
    Quad,
    Circle(u32),
    Cube,
    Sphere(u32),
    Cylinder(u32),
    Plane,
    Parametric(Primitive, u32, [u32; 11]),
    Authored(u64),
}

impl MeshKey {
    pub fn for_entity(entity: &Entity) -> Option<Self> {
        if let Some(mesh) = &entity.mesh {
            return Some(Self::Authored(mesh.revision()));
        }
        let segments = entity.segments.clamp(3, 256);
        if entity.primitive_parameters.is_some()
            || matches!(
                entity.primitive,
                Some(
                    Primitive::Pyramid
                        | Primitive::Cone
                        | Primitive::Tube
                        | Primitive::Torus
                        | Primitive::Disc
                        | Primitive::Icosphere
                        | Primitive::BeveledCube
                )
            )
        {
            let p = oxy_core::geometry::primitives::Parameters::for_entity(entity);
            return Some(Self::Parametric(entity.primitive?, segments, p.bits()));
        }
        Some(match entity.primitive? {
            Primitive::Rectangle | Primitive::Sprite => Self::Quad,
            Primitive::Circle => Self::Circle(segments),
            Primitive::Cube => Self::Cube,
            Primitive::Sphere => Self::Sphere(segments),
            Primitive::Cylinder => Self::Cylinder(segments),
            Primitive::Plane => Self::Plane,
            Primitive::Pyramid
            | Primitive::Cone
            | Primitive::Tube
            | Primitive::Torus
            | Primitive::Disc
            | Primitive::Icosphere
            | Primitive::BeveledCube => {
                unreachable!("Handled parametric form")
            }
        })
    }

    fn generate(self) -> Mesh {
        match self {
            Self::Quad => rectangle(),
            Self::Circle(segments) => circle(segments),
            Self::Cube => cube(),
            Self::Sphere(segments) => sphere(segments),
            Self::Cylinder(segments) => cylinder(segments),
            Self::Plane => plane(),
            Self::Parametric(primitive, segments, bits) => {
                let p = oxy_core::geometry::primitives::Parameters::from_bits(bits);
                oxy_core::geometry::primitives::generate(primitive, segments, p)
                    .map(|m| from_editable(&m))
                    .unwrap_or_default()
            }
            Self::Authored(_) => unreachable!("Authored data is supplied to the cache"),
        }
    }
}

#[derive(Default)]
struct CpuMeshCache {
    entries: VecDeque<(MeshKey, Arc<Mesh>)>,
    bytes: usize,
}

impl CpuMeshCache {
    fn get(
        &mut self,
        key: MeshKey,
        source: Option<&oxy_core::geometry::EditableMesh>,
    ) -> Arc<Mesh> {
        if let Some(index) = self.entries.iter().position(|(stored, _)| *stored == key) {
            let entry = self.entries.remove(index).expect("Known cache entry");
            let mesh = Arc::clone(&entry.1);
            self.entries.push_back(entry);
            return mesh;
        }
        let mut mesh = source.map(from_editable).unwrap_or_else(|| key.generate());
        if mesh.acceleration.is_empty() {
            mesh.acceleration = Arc::new(oxy_core::geometry::ray::Bvh::build(
                &mesh
                    .indices
                    .chunks_exact(3)
                    .map(|t| {
                        [
                            mesh.vertices[t[0] as usize].position,
                            mesh.vertices[t[1] as usize].position,
                            mesh.vertices[t[2] as usize].position,
                        ]
                    })
                    .collect::<Vec<_>>(),
            ));
        }
        let mesh = Arc::new(mesh);
        let bytes = mesh.byte_size();
        while !self.entries.is_empty()
            && (self.entries.len() >= 64 || self.bytes + bytes > 64 * 1024 * 1024)
        {
            self.bytes -= self
                .entries
                .pop_front()
                .expect("Non-empty cache")
                .1
                .byte_size();
        }
        self.entries.push_back((key, Arc::clone(&mesh)));
        self.bytes += bytes;
        mesh
    }
}

/// Shared by GPU upload and CPU ray picking. No entity/document state is held in this cache.
pub(crate) fn cached_primitive(key: MeshKey) -> Arc<Mesh> {
    cached(key, None)
}
pub(crate) fn cached_entity(entity: &Entity) -> Option<Arc<Mesh>> {
    let key = MeshKey::for_entity(entity)?;
    Some(if entity.mesh.is_some() {
        cached(key, entity.mesh.as_ref())
    } else {
        cached_primitive(key)
    })
}
fn cached(key: MeshKey, source: Option<&oxy_core::geometry::EditableMesh>) -> Arc<Mesh> {
    static CACHE: OnceLock<Mutex<CpuMeshCache>> = OnceLock::new();
    CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .get(key, source)
}

pub fn from_editable(source: &oxy_core::geometry::EditableMesh) -> Mesh {
    let mut mesh = Mesh {
        acceleration: Arc::clone(&source.prepared().acceleration),
        ..Default::default()
    };
    let mut starts = std::collections::HashMap::new();
    for (fi, face) in source.data().faces.iter().enumerate() {
        starts.insert(face.id, mesh.vertices.len() as u32);
        for corner in &face.corners {
            mesh.vertex(
                source.position(corner.vertex).expect("Validated vertex"),
                source.corner_normal(fi, corner),
                Vec2::from(corner.uv),
            );
        }
    }
    let flat = source.data().shading == oxy_core::geometry::Shading::Flat;
    for triangle in &source.prepared().triangles {
        if flat && source.prepared().folded.contains(&triangle.face) {
            // Each side of a fold faces its own way: with one normal the bend would not show.
            let face = source.face(triangle.face).expect("Validated face");
            let [a, b, c] = source.triangle_points(triangle);
            let normal = (b - a).cross(c - a).normalize_or_zero();
            for i in triangle.corners {
                let corner = &face.corners[i];
                let index = mesh.vertex(
                    source.position(corner.vertex).expect("Validated vertex"),
                    corner.normal.map_or(normal, Vec3::from),
                    Vec2::from(corner.uv),
                );
                mesh.indices.push(index);
            }
        } else {
            let start = starts[&triangle.face];
            mesh.indices
                .extend(triangle.corners.map(|i| start + i as u32));
        }
    }
    mesh
}

/// The edges of a mesh as lines between its points: `indices` takes `positions` two by two.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgeLines {
    pub positions: Vec<Vec3>,
    pub indices: Vec<u32>,
}

/// The edges of an editable mesh. The diagonals its faces are triangulated along are not edges
/// of it, so they are not here.
pub fn edge_lines(source: &oxy_core::geometry::EditableMesh) -> EdgeLines {
    let data = source.data();
    let places = &source.prepared().vertices;
    EdgeLines {
        positions: data
            .vertices
            .iter()
            .map(|vertex| Vec3::from(vertex.position))
            .collect(),
        indices: data
            .edges
            .iter()
            .flat_map(|edge| edge.vertices.map(|id| places[&id] as u32))
            .collect(),
    }
}

/// The edges of the piece `entity` draws, in the coordinates of its mesh: those of its editable
/// mesh or, for a shape, of the mesh the shape generates. None for a group.
pub fn entity_edge_lines(entity: &Entity) -> EdgeLines {
    match &entity.mesh {
        Some(mesh) => edge_lines(mesh),
        None => oxy_core::geometry::primitives::for_entity(entity)
            .map(|mesh| edge_lines(&mesh))
            .unwrap_or_default(),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MeshVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub acceleration: Arc<oxy_core::geometry::ray::Bvh>,
}

impl Mesh {
    fn byte_size(&self) -> usize {
        std::mem::size_of_val(self.vertices.as_slice())
            + std::mem::size_of_val(self.indices.as_slice())
            + self.acceleration.estimated_bytes()
    }

    fn vertex(&mut self, position: Vec3, normal: Vec3, uv: Vec2) -> u32 {
        let index = self.vertices.len() as u32;
        self.vertices.push(MeshVertex {
            position,
            normal,
            uv,
        });
        index
    }

    fn quad(&mut self, corners: [Vec3; 4], normal: Vec3, uv_min: Vec2, uv_max: Vec2) {
        let start = self.vertices.len() as u32;
        for (position, uv) in corners.into_iter().zip([
            Vec2::new(uv_min.x, uv_max.y),
            Vec2::new(uv_max.x, uv_max.y),
            Vec2::new(uv_max.x, uv_min.y),
            Vec2::new(uv_min.x, uv_min.y),
        ]) {
            self.vertex(position, normal, uv);
        }
        self.indices
            .extend([start, start + 1, start + 2, start, start + 2, start + 3]);
    }
}

/// A cube uses a 3-column, 2-row atlas: front, right, back / left, top, bottom.
pub fn cube() -> Mesh {
    let mut mesh = Mesh::default();
    let p = |x, y, z| Vec3::new(x, y, z) * 0.5;
    let faces = [
        (
            [
                p(-1., -1., 1.),
                p(1., -1., 1.),
                p(1., 1., 1.),
                p(-1., 1., 1.),
            ],
            Vec3::Z,
        ),
        (
            [
                p(1., -1., 1.),
                p(1., -1., -1.),
                p(1., 1., -1.),
                p(1., 1., 1.),
            ],
            Vec3::X,
        ),
        (
            [
                p(1., -1., -1.),
                p(-1., -1., -1.),
                p(-1., 1., -1.),
                p(1., 1., -1.),
            ],
            Vec3::NEG_Z,
        ),
        (
            [
                p(-1., -1., -1.),
                p(-1., -1., 1.),
                p(-1., 1., 1.),
                p(-1., 1., -1.),
            ],
            Vec3::NEG_X,
        ),
        (
            [
                p(-1., 1., 1.),
                p(1., 1., 1.),
                p(1., 1., -1.),
                p(-1., 1., -1.),
            ],
            Vec3::Y,
        ),
        (
            [
                p(-1., -1., -1.),
                p(1., -1., -1.),
                p(1., -1., 1.),
                p(-1., -1., 1.),
            ],
            Vec3::NEG_Y,
        ),
    ];
    for (index, (corners, normal)) in faces.into_iter().enumerate() {
        let uv_min = Vec2::new((index % 3) as f32 / 3., (index / 3) as f32 / 2.);
        mesh.quad(corners, normal, uv_min, uv_min + Vec2::new(1. / 3., 0.5));
    }
    mesh
}

pub fn rectangle() -> Mesh {
    let mut mesh = Mesh::default();
    mesh.quad(
        [
            Vec3::new(-0.5, -0.5, 0.),
            Vec3::new(0.5, -0.5, 0.),
            Vec3::new(0.5, 0.5, 0.),
            Vec3::new(-0.5, 0.5, 0.),
        ],
        Vec3::Z,
        Vec2::ZERO,
        Vec2::ONE,
    );
    mesh
}

pub fn plane() -> Mesh {
    let mut mesh = Mesh::default();
    mesh.quad(
        [
            Vec3::new(-0.5, 0., 0.5),
            Vec3::new(0.5, 0., 0.5),
            Vec3::new(0.5, 0., -0.5),
            Vec3::new(-0.5, 0., -0.5),
        ],
        Vec3::Y,
        Vec2::ZERO,
        Vec2::ONE,
    );
    mesh
}

pub fn circle(segments: u32) -> Mesh {
    let count = segments.clamp(3, 256);
    let mut mesh = Mesh::default();
    mesh.vertex(Vec3::ZERO, Vec3::Z, Vec2::splat(0.5));
    for index in 0..=count {
        let angle = index as f32 / count as f32 * std::f32::consts::TAU;
        let position = Vec3::new(angle.cos(), angle.sin(), 0.) * 0.5;
        mesh.vertex(
            position,
            Vec3::Z,
            Vec2::new(position.x + 0.5, 0.5 - position.y),
        );
        if index > 0 {
            mesh.indices.extend([0, index, index + 1]);
        }
    }
    mesh
}

/// Latitude-longitude sphere with an explicit seam, stable across tessellation changes.
pub fn sphere(segments: u32) -> Mesh {
    let columns = segments.clamp(3, 256);
    let rows = (columns / 2).max(2);
    let mut mesh = Mesh::default();
    for row in 0..=rows {
        let v = row as f32 / rows as f32;
        let latitude = v * std::f32::consts::PI;
        for column in 0..=columns {
            let u = column as f32 / columns as f32;
            let longitude = u * std::f32::consts::TAU;
            let normal = Vec3::new(
                latitude.sin() * longitude.sin(),
                latitude.cos(),
                latitude.sin() * longitude.cos(),
            );
            mesh.vertex(normal * 0.5, normal, Vec2::new(u, v));
        }
    }
    for row in 0..rows {
        for column in 0..columns {
            let a = row * (columns + 1) + column;
            let b = a + columns + 1;
            mesh.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    mesh
}

/// Cylinder: side on the upper half of the PNG; caps in the lower two squares.
pub fn cylinder(segments: u32) -> Mesh {
    let count = segments.clamp(3, 256);
    let mut mesh = Mesh::default();
    for index in 0..=count {
        let u = index as f32 / count as f32;
        let angle = u * std::f32::consts::TAU;
        let normal = Vec3::new(angle.sin(), 0., angle.cos());
        mesh.vertex(normal * 0.5 + Vec3::Y * 0.5, normal, Vec2::new(u, 0.));
        mesh.vertex(normal * 0.5 - Vec3::Y * 0.5, normal, Vec2::new(u, 0.5));
        if index < count {
            let a = index * 2;
            mesh.indices.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
        }
    }
    for (sign, center_u) in [(1., 0.25), (-1., 0.75)] {
        let center = mesh.vertex(
            Vec3::Y * sign * 0.5,
            Vec3::Y * sign,
            Vec2::new(center_u, 0.75),
        );
        for index in 0..=count {
            let angle = index as f32 / count as f32 * std::f32::consts::TAU;
            let x = angle.sin();
            let z = angle.cos();
            mesh.vertex(
                Vec3::new(x, sign, z) * 0.5,
                Vec3::Y * sign,
                Vec2::new(center_u + x * 0.25, 0.75 + z * 0.25),
            );
            if index > 0 {
                if sign > 0. {
                    mesh.indices
                        .extend([center, center + index + 1, center + index]);
                } else {
                    mesh.indices
                        .extend([center, center + index, center + index + 1]);
                }
            }
        }
    }
    mesh
}

/// Möller-Trumbore with barycentric coordinates for exact UV painting.
pub fn ray_triangle(origin: Vec3, direction: Vec3, points: [Vec3; 3]) -> Option<(f32, [f32; 3])> {
    let edge1 = points[1] - points[0];
    let edge2 = points[2] - points[0];
    let cross = direction.cross(edge2);
    let determinant = edge1.dot(cross);
    if determinant.abs() < 1e-7 {
        return None;
    }
    let inv = determinant.recip();
    let offset = origin - points[0];
    let u = offset.dot(cross) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = offset.cross(edge1);
    let v = direction.dot(q) * inv;
    if v < 0. || u + v > 1. {
        return None;
    }
    let distance = edge2.dot(q) * inv;
    (distance >= 0.).then_some((distance, [1. - u - v, u, v]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_ignores_object_state_but_keeps_curved_topology() {
        let mut first = Entity::new("Original", Some(Primitive::Cube));
        let key = MeshKey::for_entity(&first);
        first.dimensions = [8., 0.4, 3.];
        first.transform.position = [100., -3., 4.];
        first.transform.rotation = [0.2, 0.6, 0.1];
        first.transform.scale = [-1., 2., 3.];
        first.transform.pivot = [0.3, 0.1, 0.];
        first.material.color = [0.2, 0.4, 0.8, 0.5];
        first.material.texture = Some("texture-stable-id".into());
        first.segments = 80;
        assert_eq!(key, MeshKey::for_entity(&first));
        first.primitive = Some(Primitive::Sphere);
        let sphere = MeshKey::for_entity(&first);
        first.segments = 81;
        assert_ne!(sphere, MeshKey::for_entity(&first));
        first.segments = 0;
        assert_eq!(MeshKey::for_entity(&first), Some(MeshKey::Sphere(3)));
        first.segments = 999;
        assert_eq!(MeshKey::for_entity(&first), Some(MeshKey::Sphere(256)));
        first.primitive = Some(Primitive::Sprite);
        let sprite = MeshKey::for_entity(&first);
        first.primitive = Some(Primitive::Rectangle);
        assert_eq!(sprite, MeshKey::for_entity(&first));
    }

    #[test]
    fn cpu_cache_reuses_geometry_and_evicts_without_invalidating_references() {
        let mut cache = CpuMeshCache::default();
        let first = cache.get(MeshKey::Sphere(24), None);
        assert!(Arc::ptr_eq(&first, &cache.get(MeshKey::Sphere(24), None)));
        let triangle_count = first.indices.len();
        for segments in 32..100 {
            cache.get(MeshKey::Circle(segments), None);
        }
        assert!(cache.entries.len() <= 64);
        assert!(cache.bytes <= 64 * 1024 * 1024);
        assert_eq!(first.indices.len(), triangle_count);
        assert!(!Arc::ptr_eq(&first, &cache.get(MeshKey::Sphere(24), None)));
    }

    #[test]
    fn primitives_have_valid_meshes_and_uvs() {
        for mesh in [
            cube(),
            rectangle(),
            plane(),
            circle(16),
            sphere(24),
            cylinder(24),
        ] {
            assert!(!mesh.indices.is_empty());
            assert_eq!(mesh.indices.len() % 3, 0);
            for index in &mesh.indices {
                assert!((*index as usize) < mesh.vertices.len());
            }
            for vertex in mesh.vertices {
                assert!(vertex.position.is_finite());
                assert!((vertex.normal.length() - 1.).abs() < 0.001);
                assert!(vertex.uv.cmpge(Vec2::ZERO).all() && vertex.uv.cmple(Vec2::ONE).all());
            }
        }
    }

    #[test]
    fn each_side_of_a_folded_face_is_lit_on_its_own() {
        use oxy_core::geometry::{Corner, EditableMesh, MeshData};
        let mut data = MeshData::default();
        let corners = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.5], [0., 1., 0.]]
            .into_iter()
            .map(|p| Corner {
                vertex: data.add_vertex(Vec3::from_array(p)).unwrap(),
                uv: [p[0], p[1]],
                normal: None,
            })
            .collect();
        data.add_face(corners).unwrap();
        data.complete_edges().unwrap();
        let mesh = from_editable(&EditableMesh::new(data).unwrap());
        assert_eq!(mesh.indices.len(), 6);
        let normal = |i: usize| mesh.vertices[mesh.indices[i] as usize].normal;
        assert!(
            normal(0).abs_diff_eq(normal(2), 1e-6),
            "one side, one normal"
        );
        assert!(
            normal(0).dot(normal(3)) < 0.999,
            "the two sides of the fold must not share a normal"
        );
    }

    /// The sides of the triangles `mesh` draws, each once whichever way it runs.
    fn triangle_sides(mesh: &Mesh) -> Vec<[Vec3; 2]> {
        let mut sides: Vec<[Vec3; 2]> = Vec::new();
        for triangle in mesh.indices.chunks_exact(3) {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let side = [a, b].map(|i| mesh.vertices[triangle[i] as usize].position);
                if side[0].distance(side[1]) > 1e-6 && !is_among(side, &sides) {
                    sides.push(side);
                }
            }
        }
        sides
    }
    fn is_among([a, b]: [Vec3; 2], sides: &[[Vec3; 2]]) -> bool {
        sides.iter().any(|[p, q]| {
            (a.abs_diff_eq(*p, 1e-5) && b.abs_diff_eq(*q, 1e-5))
                || (a.abs_diff_eq(*q, 1e-5) && b.abs_diff_eq(*p, 1e-5))
        })
    }
    fn lines_of(edges: &EdgeLines) -> Vec<[Vec3; 2]> {
        edges
            .indices
            .chunks_exact(2)
            .map(|ends| [ends[0], ends[1]].map(|i| edges.positions[i as usize]))
            .collect()
    }

    #[test]
    fn the_edges_of_a_mesh_leave_out_the_diagonals_of_its_triangles() {
        use oxy_core::geometry::primitives::generate;
        let cube = generate(Primitive::Cube, 8, Default::default()).unwrap();
        let edges = edge_lines(&cube);
        assert_eq!(edges.positions.len(), 8);
        assert_eq!(edges.indices.len(), 12 * 2);
        let lines = lines_of(&edges);
        // An edge of the unit cube is 1 long; the diagonal of a face would be √2.
        for [a, b] in &lines {
            assert!((a.distance(*b) - 1.).abs() < 1e-6, "{a} {b}");
        }
        // The triangles drawn have six more sides: the diagonal of each face.
        let sides = triangle_sides(&from_editable(&cube));
        assert_eq!(sides.len(), 18);
        assert!(lines.iter().all(|line| is_among(*line, &sides)));
    }

    #[test]
    fn a_folded_face_shows_its_four_edges_and_not_the_fold() {
        use oxy_core::geometry::{Corner, EditableMesh, MeshData};
        let mut data = MeshData::default();
        let corners = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.5], [0., 1., 0.]]
            .into_iter()
            .map(|p| Corner {
                vertex: data.add_vertex(Vec3::from_array(p)).unwrap(),
                uv: [p[0], p[1]],
                normal: None,
            })
            .collect();
        data.add_face(corners).unwrap();
        data.complete_edges().unwrap();
        let mesh = EditableMesh::new(data).unwrap();
        assert_eq!(edge_lines(&mesh).indices.len(), 4 * 2);
        assert_eq!(triangle_sides(&from_editable(&mesh)).len(), 5);
    }

    #[test]
    fn the_edges_of_a_shape_are_those_of_the_mesh_it_generates_and_lie_on_what_is_drawn() {
        for primitive in [
            Primitive::Cube,
            Primitive::Plane,
            Primitive::Sphere,
            Primitive::Cylinder,
            Primitive::Pyramid,
            Primitive::Cone,
            Primitive::Tube,
            Primitive::Torus,
            Primitive::Disc,
            Primitive::BeveledCube,
        ] {
            let mut entity = Entity::new("Forma", Some(primitive));
            entity.segments = 12;
            // The lines are in the coordinates of the mesh: the size of the piece is its own.
            entity.dimensions = [3., 0.5, 2.];
            let generated = oxy_core::geometry::primitives::for_entity(&entity).unwrap();
            let edges = entity_edge_lines(&entity);
            assert_eq!(
                edges.indices.len(),
                generated.data().edges.len() * 2,
                "{primitive:?}"
            );
            let drawn = cached_entity(&entity).unwrap();
            let sides = triangle_sides(&drawn);
            let lines = lines_of(&edges);
            assert!(
                lines.iter().all(|line| is_among(*line, &sides)),
                "{primitive:?}: an edge is off the surface drawn"
            );
            assert!(
                lines.len() < sides.len(),
                "{primitive:?}: diagonals left out"
            );
        }
        assert_eq!(
            entity_edge_lines(&Entity::new("Grupo", None)),
            EdgeLines::default()
        );
        // An icosphere is all triangles: every side drawn is an edge of it, and none is left out.
        let ball = Entity::new("Bola", Some(Primitive::Icosphere));
        let edges = entity_edge_lines(&ball);
        let sides = triangle_sides(&cached_entity(&ball).unwrap());
        assert_eq!(edges.indices.len(), 120 * 2);
        assert_eq!(lines_of(&edges).len(), sides.len());
        assert!(lines_of(&edges).iter().all(|line| is_among(*line, &sides)));
        // The shapes that came later are always drawn from their parameters, each on its own key.
        let key = |primitive, change: fn(&mut Entity)| {
            let mut entity = Entity::new("Forma", Some(primitive));
            change(&mut entity);
            MeshKey::for_entity(&entity).unwrap()
        };
        for primitive in [
            Primitive::Torus,
            Primitive::Disc,
            Primitive::Icosphere,
            Primitive::BeveledCube,
        ] {
            assert!(matches!(
                key(primitive, |_| {}),
                MeshKey::Parametric(found, 24, _) if found == primitive
            ));
        }
        let parameters = oxy_core::geometry::primitives::Parameters::default;
        assert_ne!(
            key(Primitive::BeveledCube, |_| {}),
            key(Primitive::BeveledCube, |e| {
                e.primitive_parameters = Some(oxy_core::geometry::primitives::Parameters {
                    bevel: [0.2, 0.1, 0.1],
                    ..Default::default()
                })
            })
        );
        assert_eq!(
            oxy_core::geometry::primitives::Parameters::from_bits(parameters().bits()),
            parameters()
        );
        // An edited mesh shows its own edges, not those of the shape it came from.
        let mut entity = Entity::new("Peça", Some(Primitive::Cube));
        oxy_core::geometry::primitives::convert(&mut entity).unwrap();
        assert_eq!(entity_edge_lines(&entity).indices.len(), 12 * 2);
    }

    #[test]
    fn the_edges_of_a_large_mesh_are_listed_once_for_the_cache() {
        // The largest mesh the editor's guide cites: 49,928 triangles.
        let plane = oxy_core::geometry::primitives::generate(
            Primitive::Plane,
            8,
            oxy_core::geometry::primitives::Parameters {
                plane_divisions: [158; 2],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(plane.prepared().triangles.len(), 49_928);
        let start = std::time::Instant::now();
        let edges = edge_lines(&plane);
        let elapsed = start.elapsed();
        assert_eq!(edges.positions.len(), 159 * 159);
        assert_eq!(edges.indices.len(), 2 * 158 * 159 * 2);
        assert!(
            edges
                .indices
                .iter()
                .all(|index| (*index as usize) < edges.positions.len())
        );
        // Shown with --nocapture: what a cache miss costs on the CPU, before the upload.
        eprintln!(
            "edge_lines: {} edges of {} triangles in {elapsed:?}",
            edges.indices.len() / 2,
            plane.prepared().triangles.len()
        );
    }

    #[test]
    fn ray_reports_barycentric_uv() {
        let triangle = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let (distance, barycentric) =
            ray_triangle(Vec3::new(0.25, 0.25, 1.), Vec3::NEG_Z, triangle).unwrap();
        assert!((distance - 1.).abs() < 1e-6);
        assert_eq!(barycentric, [0.5, 0.25, 0.25]);
        assert!(ray_triangle(Vec3::new(2., 2., 1.), Vec3::NEG_Z, triangle).is_none());
    }
}
