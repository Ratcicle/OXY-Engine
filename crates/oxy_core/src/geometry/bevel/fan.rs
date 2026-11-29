//! The faces and edges around a vertex a bevel touches, in order around it: which edges are
//! flat or fold convex, the angle each face makes at the vertex and the runs of coplanar faces
//! (sectors), which the strips take as one face each. Everything is in f64, measured from the
//! vertex.
use super::super::{ComponentId as Id, EditableMesh, pair};
use glam::DVec3;
use std::collections::BTreeMap;
use std::f64::consts::TAU;

/// Below this angle between the normals of its two faces, in radians, an edge is flat: the
/// limit below which the clip refuses a selected edge as flat.
pub(super) const FLAT: f64 = 0.001;

/// One face around the vertex and the edge before it.
#[derive(Clone, Debug)]
pub(super) struct Spoke {
    /// The edge between the face before and this one, an index into the edges of the mesh.
    /// This face runs along it toward the vertex.
    pub edge: usize,
    /// The other end of `edge`.
    pub other: Id,
    /// The face, an index into the faces of the mesh. It runs from the vertex along the edge of
    /// the next spoke.
    pub face: usize,
    /// The unit normal of `face`.
    pub normal: DVec3,
    /// The inner angle of `face` at the vertex, in radians, from 0 to 2π: above π on the
    /// concave side of an outline.
    pub angle: f64,
    /// Whether the faces on the two sides of `edge` are coplanar.
    pub flat: bool,
    /// Whether the faces on the two sides of `edge` meet pointing out of the piece.
    pub convex: bool,
    /// In a fan of sectors ([`Fan::merged`]), the faces after `face` in its sector, each with the
    /// flat edge before it, in order around the vertex; `angle` is then the sector's. Empty in a
    /// fan of faces.
    pub passive: Vec<Passive>,
}

/// A flat edge inside a sector and the face after it.
#[derive(Clone, Debug)]
pub(super) struct Passive {
    pub edge: usize,
    /// The other end of `edge`.
    pub other: Id,
    pub face: usize,
    /// The inner angle of `face` at the vertex.
    pub angle: f64,
}

/// The faces and edges around one vertex, each face between the edge of its spoke and the edge
/// of the next one. The surface is closed around the vertex, so the list closes.
#[derive(Clone, Debug)]
pub(super) struct Fan {
    pub vertex: Id,
    pub position: DVec3,
    pub spokes: Vec<Spoke>,
}

pub(super) fn point(mesh: &EditableMesh, vertex: Id) -> DVec3 {
    mesh.position(vertex)
        .expect("a validated vertex")
        .as_dvec3()
}

/// The unit normal of a face, in f64 and relative to its first corner, as the triangulation
/// measures it: far from the origin a small face keeps its direction.
pub(super) fn face_normal(mesh: &EditableMesh, face: usize) -> DVec3 {
    let corners = &mesh.data().faces[face].corners;
    let origin = point(mesh, corners[0].vertex);
    let points: Vec<DVec3> = corners
        .iter()
        .map(|c| point(mesh, c.vertex) - origin)
        .collect();
    let count = points.len();
    (0..count)
        .map(|i| points[i].cross(points[(i + 1) % count]))
        .sum::<DVec3>()
        .normalize_or_zero()
}

/// The side of `face` along `edge`, as the face runs it: from, to.
pub(super) fn side(mesh: &EditableMesh, edge: usize, face: usize) -> Option<(DVec3, DVec3)> {
    let &(_, corner) = mesh.prepared().incident_faces[edge]
        .iter()
        .find(|(f, _)| *f == face)?;
    let corners = &mesh.data().faces[face].corners;
    Some((
        point(mesh, corners[corner].vertex),
        point(mesh, corners[(corner + 1) % corners.len()].vertex),
    ))
}

/// Whether the two faces of `edge` meet pointing out of the piece, the rule of the clip: the
/// inside of a face is to the left of its outline.
pub(super) fn convex(mesh: &EditableMesh, edge: usize, normals: [DVec3; 2]) -> bool {
    let [(_, _), (second, _)] = mesh.prepared().incident_faces[edge][..] else {
        return false;
    };
    let Some((from, to)) = side(mesh, edge, second) else {
        return false;
    };
    normals[0].dot(normals[1].cross(to - from)) < 0.
}

/// The angle of the direction `to` from the direction `from`, turning about `normal`, from 0
/// to 2π.
pub(super) fn turn(from: DVec3, to: DVec3, normal: DVec3) -> f64 {
    let angle = normal.dot(from.cross(to)).atan2(from.dot(to));
    if angle < 0. { angle + TAU } else { angle }
}

/// The edges of the mesh at each of `vertices`, as indices, in the order of the mesh. One pass
/// over the edges for all of them.
pub(super) fn edges_at(mesh: &EditableMesh, vertices: &[Id]) -> BTreeMap<Id, Vec<usize>> {
    let mut at: BTreeMap<Id, Vec<usize>> = vertices.iter().map(|&v| (v, Vec::new())).collect();
    for (i, edge) in mesh.data().edges.iter().enumerate() {
        for v in edge.vertices {
            if let Some(list) = at.get_mut(&v) {
                list.push(i);
            }
        }
    }
    at
}

/// The fan of `vertex`, given the edges at it. None when the faces around it do not close into
/// one ring: the vertex is not a manifold one (two pieces touching at a corner), an edge at it
/// lies on one face only, or two faces run an edge the same way.
pub(super) fn around(mesh: &EditableMesh, vertex: Id, edges: &[usize]) -> Option<Fan> {
    let prepared = mesh.prepared();
    let faces = &mesh.data().faces;
    // Each face at the vertex runs exactly one of its sides there toward it.
    let mut incoming = BTreeMap::<usize, (usize, usize)>::new();
    let mut by_edge = BTreeMap::<usize, usize>::new();
    for &edge in edges {
        for &(face, corner) in &prepared.incident_faces[edge] {
            let corners = &faces[face].corners;
            let next = (corner + 1) % corners.len();
            if corners[next].vertex == vertex {
                incoming.insert(face, (edge, next));
                if by_edge.insert(edge, face).is_some() {
                    return None;
                }
            }
        }
    }
    let (&start, _) = incoming.first_key_value()?;
    let position = point(mesh, vertex);
    let mut spokes = Vec::with_capacity(incoming.len());
    let mut face = start;
    loop {
        let (edge, corner) = incoming[&face];
        let corners = &faces[face].corners;
        let count = corners.len();
        let next = corners[(corner + 1) % count].vertex;
        let previous = corners[(corner + count - 1) % count].vertex;
        let normal = face_normal(mesh, face);
        let ends = mesh.data().edges[edge].vertices;
        spokes.push(Spoke {
            edge,
            other: if ends[0] == vertex { ends[1] } else { ends[0] },
            face,
            normal,
            angle: turn(
                point(mesh, next) - position,
                point(mesh, previous) - position,
                normal,
            ),
            flat: false,
            convex: false,
            passive: Vec::new(),
        });
        // The side that leaves the vertex is the side the next face runs toward it.
        let leaving = *prepared.edge_pairs.get(&pair([vertex, next]))?;
        face = *by_edge.get(&leaving)?;
        if face == start {
            break;
        }
        if spokes.len() >= incoming.len() {
            return None;
        }
    }
    if spokes.len() != incoming.len() {
        return None;
    }
    let count = spokes.len();
    for i in 0..count {
        let before = spokes[(i + count - 1) % count].normal;
        let (edge, normal) = (spokes[i].edge, spokes[i].normal);
        spokes[i].flat = before.dot(normal).clamp(-1., 1.).acos() < FLAT;
        // `convex` takes the normals in the order the edge lists its faces.
        let first = prepared.incident_faces[edge][0].0;
        let normals = if first == spokes[i].face {
            [normal, before]
        } else {
            [before, normal]
        };
        spokes[i].convex = convex(mesh, edge, normals);
    }
    Some(Fan {
        vertex,
        position,
        spokes,
    })
}

impl Fan {
    /// The spoke whose face, or one of the faces of whose sector, is `face`.
    pub(super) fn of_face(&self, face: usize) -> Option<usize> {
        self.spokes
            .iter()
            .position(|s| s.face == face || s.passive.iter().any(|p| p.face == face))
    }
    /// The spoke after `i`, around the vertex.
    pub(super) fn next(&self, i: usize) -> usize {
        (i + 1) % self.spokes.len()
    }
    /// The faces of spoke `i`, in order around the vertex: its own and those of its sector.
    pub(super) fn faces(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let spoke = &self.spokes[i];
        std::iter::once(spoke.face).chain(spoke.passive.iter().map(|p| p.face))
    }
    /// The fan with one spoke for each sector: its first face and the edge before it, the sum
    /// of the angles of its faces, and the others in `passive`. A fan with no flat edge is the
    /// same fan.
    pub(super) fn merged(&self) -> Fan {
        let count = self.spokes.len();
        let spokes = self
            .sectors()
            .into_iter()
            .map(|(start, faces)| {
                let mut spoke = self.spokes[start].clone();
                spoke.passive = (1..faces)
                    .map(|k| {
                        let s = &self.spokes[(start + k) % count];
                        Passive {
                            edge: s.edge,
                            other: s.other,
                            face: s.face,
                            angle: s.angle,
                        }
                    })
                    .collect();
                spoke.angle += spoke.passive.iter().map(|p| p.angle).sum::<f64>();
                spoke
            })
            .collect();
        Fan {
            vertex: self.vertex,
            position: self.position,
            spokes,
        }
    }
    /// The runs of coplanar faces around the vertex, as the spoke each one starts at (its edge
    /// is not flat) and how many faces it has, in order around the vertex. A fan with no fold
    /// at all is one sector.
    pub(super) fn sectors(&self) -> Vec<(usize, usize)> {
        let count = self.spokes.len();
        let starts: Vec<usize> = (0..count).filter(|&i| !self.spokes[i].flat).collect();
        if starts.is_empty() {
            return vec![(0, count)];
        }
        starts
            .iter()
            .enumerate()
            .map(|(k, &start)| {
                let end = starts[(k + 1) % starts.len()];
                (start, (end + count - start - 1) % count + 1)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Primitive;
    use crate::geometry::{
        Corner, MeshData,
        curve::{self, Curve, Fill, Plate, Point, Shape, Side},
        primitives::{self, Parameters},
    };
    use glam::{Mat4, Vec2, Vec3};
    use std::f64::consts::{FRAC_PI_2, PI};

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
    fn fan_at(mesh: &EditableMesh, p: Vec3) -> Option<Fan> {
        let v = vertex_at(mesh, p);
        let edges = edges_at(mesh, &[v]);
        around(mesh, v, &edges[&v])
    }
    /// Each face of the fan has the edge of its spoke and the next one as its two sides at the
    /// vertex, running toward it along the first.
    fn consistent(mesh: &EditableMesh, fan: &Fan) {
        for (i, spoke) in fan.spokes.iter().enumerate() {
            let corners = &mesh.data().faces[spoke.face].corners;
            let count = corners.len();
            let at = corners.iter().position(|c| c.vertex == fan.vertex).unwrap();
            let before = corners[(at + count - 1) % count].vertex;
            let after = corners[(at + 1) % count].vertex;
            assert_eq!(
                mesh.prepared().edge_pairs[&pair([before, fan.vertex])],
                spoke.edge
            );
            let next = &fan.spokes[fan.next(i)];
            assert_eq!(
                mesh.prepared().edge_pairs[&pair([after, fan.vertex])],
                next.edge
            );
            assert_eq!(spoke.other, before);
        }
    }

    #[test]
    fn a_cube_corner_has_three_square_faces_in_order() {
        let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
        let fan = fan_at(&cube, Vec3::splat(0.5)).unwrap();
        assert_eq!(fan.spokes.len(), 3);
        consistent(&cube, &fan);
        for spoke in &fan.spokes {
            assert!((spoke.angle - FRAC_PI_2).abs() < 1e-9);
            assert!(spoke.convex && !spoke.flat);
            assert!((spoke.normal.length() - 1.).abs() < 1e-12);
        }
        // Seen from outside, the faces go around the corner one way: each normal turns to the
        // next about the outward diagonal the same way.
        let out = DVec3::ONE.normalize();
        let way: Vec<f64> = (0..3)
            .map(|i| {
                let (a, b) = (fan.spokes[i].normal, fan.spokes[(i + 1) % 3].normal);
                out.dot(a.cross(b))
            })
            .collect();
        assert!(
            way.iter()
                .all(|w| w.signum() == way[0].signum() && w.abs() > 0.1)
        );
        assert_eq!(fan.sectors().len(), 3);
    }

    #[test]
    fn the_concave_corner_of_an_l_plate() {
        let curve = Curve {
            points: [
                (0., 0.),
                (0.6, 0.),
                (0.6, 0.2),
                (0.2, 0.2),
                (0.2, 0.6),
                (0., 0.6),
            ]
            .iter()
            .map(|&(x, y)| Point {
                at: Vec2::new(x, y),
                corner: true,
            })
            .collect(),
            closed: true,
            segments: 1,
            mirror: None,
        };
        let shape = Shape::Plate(Plate {
            thickness: 0.1,
            side: Side::Center,
            smooth_walls: true,
            fill: Fill::Single,
        });
        let plate = curve::build(&curve, &shape, Mat4::IDENTITY).unwrap().mesh;
        let fan = fan_at(&plate, Vec3::new(0.2, 0.2, 0.05)).unwrap();
        assert_eq!(fan.spokes.len(), 3);
        consistent(&plate, &fan);
        let cap = fan.spokes.iter().find(|s| s.normal.z > 0.99).unwrap();
        assert!((cap.angle - 1.5 * PI).abs() < 1e-6, "{}", cap.angle);
        // The upright of the corner folds in; the two cap edges fold out.
        for spoke in &fan.spokes {
            let other = point(&plate, spoke.other);
            let upright = (other.z + 0.05).abs() < 1e-6;
            assert_eq!(spoke.convex, !upright, "{other}");
            if !upright {
                // A wall meets the cap square.
                assert!((spoke.angle - FRAC_PI_2).abs() < 1e-6 || spoke.normal.z > 0.99);
            }
        }
        // The convex corner beside it: all three square and convex.
        let fan = fan_at(&plate, Vec3::new(0.6, 0.2, 0.05)).unwrap();
        consistent(&plate, &fan);
        assert!(
            fan.spokes
                .iter()
                .all(|s| s.convex && (s.angle - FRAC_PI_2).abs() < 1e-6)
        );
    }

    #[test]
    fn a_tube_cap_is_one_sector_of_quads() {
        // The ends of a tube are rings of quads: around a vertex of the outer rim the two quads
        // of the cap are coplanar, so the radial edge between them is flat.
        let tube = primitives::generate(Primitive::Tube, 8, Parameters::default()).unwrap();
        let top = tube
            .data()
            .vertices
            .iter()
            .map(|v| Vec3::from(v.position))
            .find(|p| (p.y - 0.5).abs() < 1e-5 && Vec2::new(p.x, p.z).length() > 0.49)
            .unwrap();
        let fan = fan_at(&tube, top).unwrap();
        consistent(&tube, &fan);
        assert_eq!(fan.spokes.len(), 4);
        assert_eq!(fan.spokes.iter().filter(|s| s.flat).count(), 1);
        let sectors = fan.sectors();
        assert_eq!(sectors.len(), 3);
        // The cap's sector has two faces, the walls one each, and the angles of the cap's
        // faces add up to a straight angle or less.
        let (start, count) = *sectors.iter().find(|(_, n)| *n == 2).unwrap();
        let cap_angle: f64 = (0..count).map(|k| fan.spokes[(start + k) % 4].angle).sum();
        assert!(cap_angle < PI, "{cap_angle}");
        assert!(fan.spokes[(start + 1) % 4].flat && !fan.spokes[start].flat);
        assert_eq!(sectors.iter().map(|(_, n)| n).sum::<usize>(), 4);
        // Merged, the cap is one spoke with the flat edge inside it, and the angles add up.
        let merged = fan.merged();
        assert_eq!(merged.spokes.len(), 3);
        let second = &fan.spokes[(start + 1) % 4];
        let cap = merged.of_face(fan.spokes[start].face).unwrap();
        assert_eq!(merged.of_face(second.face), Some(cap));
        assert_eq!(merged.spokes[cap].edge, fan.spokes[start].edge);
        assert_eq!(merged.spokes[cap].passive.len(), 1);
        assert_eq!(merged.spokes[cap].passive[0].edge, second.edge);
        assert_eq!(
            merged.faces(cap).collect::<Vec<_>>(),
            [fan.spokes[start].face, second.face]
        );
        assert!((merged.spokes[cap].angle - cap_angle).abs() < 1e-12);
        assert!(merged.spokes.iter().all(|s| !s.flat));
        let total = |fan: &Fan| fan.spokes.iter().map(|s| s.angle).sum::<f64>();
        assert!((total(&merged) - total(&fan)).abs() < 1e-12);
    }

    #[test]
    fn two_pieces_touching_at_a_corner_have_no_fan() {
        // Two tetrahedra that share only the vertex at the origin.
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
        assert!(fan_at(&mesh, Vec3::ZERO).is_none());
        // Each other corner of the two is an ordinary one.
        let fan = fan_at(&mesh, Vec3::X).unwrap();
        assert_eq!(fan.spokes.len(), 3);
        consistent(&mesh, &fan);
        assert!(fan.spokes.iter().all(|s| s.convex && !s.flat));
    }
}
