use glam::Vec3;
use oxy_core::{
    document::Primitive,
    geometry::{
        primitives::Parameters,
        selection::{Mode, Selection},
        *,
    },
};
fn cube() -> EditableMesh {
    primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap()
}
fn selection(mode: Mode, ids: Vec<u32>) -> Selection {
    Selection {
        mode,
        ids,
        through: false,
    }
}
fn closed(mesh: &EditableMesh) {
    for uses in &mesh.prepared().incident_faces {
        assert_eq!(uses.len(), 2);
        let (a, ac) = uses[0];
        let (b, bc) = uses[1];
        assert_ne!(
            mesh.data().faces[a].corners[ac].vertex,
            mesh.data().faces[b].corners[bc].vertex
        );
    }
    assert_eq!(
        mesh.data().vertices.len() as isize - mesh.data().edges.len() as isize
            + mesh.data().faces.len() as isize,
        2
    );
}
#[test]
fn circular_edge_profile_adds_real_segments_and_preserves_closed_cube() {
    let mesh = cube();
    let edge = mesh
        .data()
        .edges
        .iter()
        .find(|e| {
            e.vertices.iter().all(|&id| {
                let p = mesh.position(id).unwrap();
                p.x == 0.5 && p.z == 0.5
            })
        })
        .unwrap()
        .id;
    for count in [1, 2, 4, 8] {
        let out = bevel::apply(&mesh, &selection(Mode::Edge, vec![edge]), 0.15, count)
            .unwrap_or_else(|e| panic!("{count}: {e}"));
        let m = &out.mesh;
        closed(m);
        assert_eq!(m.data().faces.len(), 6 + count as usize);
        assert_eq!(m.data().vertices.len(), 8 + count as usize * 2);
        for v in m
            .data()
            .vertices
            .iter()
            .filter(|v| !mesh.prepared().vertices.contains_key(&v.id))
        {
            let p = Vec3::from(v.position);
            let r = ((p.x - 0.35).powi(2) + (p.z - 0.35).powi(2)).sqrt();
            assert!((r - 0.15).abs() < 2e-5, "radius {r}");
        }
        let mapped = atlas::allocate(m, &out.new_faces, [512, 512], 2).unwrap();
        assert_eq!(mapped.mesh.data().faces.len(), m.data().faces.len());
    }
}
#[test]
fn adjacent_edge_chains_and_all_cube_junctions_have_no_holes() {
    let mesh = cube();
    let v = mesh.data().vertices[0].id;
    let edges = mesh
        .data()
        .edges
        .iter()
        .filter(|e| e.vertices.contains(&v))
        .map(|e| e.id)
        .collect::<Vec<_>>();
    for ids in [
        edges[..2].to_vec(),
        edges,
        mesh.data().edges.iter().map(|e| e.id).collect(),
    ] {
        for segments in [1, 2, 4, 8] {
            let out = bevel::apply(&mesh, &selection(Mode::Edge, ids.clone()), 0.1, segments)
                .unwrap_or_else(|e| panic!("{} edges / {segments}: {e}", ids.len()));
            closed(&out.mesh);
            assert!(out.mesh.data().faces.len() > mesh.data().faces.len());
        }
    }
}
#[test]
fn convex_vertices_have_real_subdivision_and_multiple_corners_are_safe() {
    let mesh = cube();
    for ids in [
        vec![mesh.data().vertices[0].id],
        vec![mesh.data().vertices[0].id, mesh.data().vertices[7].id],
    ] {
        let mut previous = 0;
        for segments in [1, 2, 4, 8] {
            let out = bevel::apply(&mesh, &selection(Mode::Vertex, ids.clone()), 0.2, segments)
                .unwrap_or_else(|e| panic!("{segments}: {e}"));
            closed(&out.mesh);
            assert!(out.mesh.data().faces.len() > previous);
            previous = out.mesh.data().faces.len();
        }
    }
}
#[test]
fn width_and_invalid_selections_are_rejected_without_changing_source() {
    let mesh = cube();
    let before = serde_json::to_vec(&mesh).unwrap();
    let s = selection(Mode::Edge, vec![mesh.data().edges[0].id]);
    for width in [0., -1., 0.5, 1., f32::NAN] {
        assert!(bevel::apply(&mesh, &s, width, 4).is_err());
    }
    let open = edit::delete(
        &mesh,
        &selection(Mode::Face, vec![mesh.data().faces[0].id]),
        true,
    )
    .unwrap();
    assert!(bevel::apply(&open, &s, 0.1, 4).is_err());
    assert_eq!(serde_json::to_vec(&mesh).unwrap(), before);
}
#[test]
fn exposed_prism_edges_preserve_the_hollow_tube() {
    let mesh = primitives::generate(Primitive::Tube, 8, Parameters::default()).unwrap();
    let edge = mesh
        .data()
        .edges
        .iter()
        .find(|e| {
            let a = mesh.position(e.vertices[0]).unwrap();
            let b = mesh.position(e.vertices[1]).unwrap();
            a.truncate().is_finite() && (a.y - b.y).abs() > 0.9 && a.x * a.x + a.z * a.z > 0.24
        })
        .unwrap()
        .id;
    let out = bevel::apply(&mesh, &selection(Mode::Edge, vec![edge]), 0.02, 4).unwrap();
    let m = &out.mesh;
    assert!(m.prepared().incident_faces.iter().all(|f| f.len() == 2));
    assert!(
        m.prepared()
            .acceleration
            .hit(Vec3::new(0., 2., 0.), -Vec3::Y, |i| m
                .triangle_points(&m.prepared().triangles[i]))
            .is_none()
    );
}

fn volume(mesh: &EditableMesh) -> f32 {
    mesh.prepared()
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = mesh.triangle_points(t);
            a.dot(b.cross(c)) / 6.
        })
        .sum()
}
/// A unit cube with a block half as wide risen 0.25 from the middle of its top.
fn risen_block() -> EditableMesh {
    let mesh = cube();
    let top = mesh
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners
                .iter()
                .all(|c| mesh.position(c.vertex).unwrap().y == 0.5)
        })
        .unwrap()
        .id;
    inset::apply(
        &mesh,
        &selection(Mode::Face, vec![top]),
        50.,
        Vec3::new(0., 0.25, 0.),
        false,
    )
    .unwrap()
    .mesh
}
/// Edges of the block by the heights of their two ends.
fn block_edges(mesh: &EditableMesh, low: f32, high: f32) -> Vec<u32> {
    mesh.data()
        .edges
        .iter()
        .filter(|e| {
            let mut ys = e.vertices.map(|v| mesh.position(v).unwrap().y);
            ys.sort_by(f32::total_cmp);
            (ys[0] - low).abs() < 1e-5
                && (ys[1] - high).abs() < 1e-5
                && e.vertices
                    .iter()
                    .all(|&v| mesh.position(v).unwrap().x.abs() < 0.3)
        })
        .map(|e| e.id)
        .collect()
}
#[test]
fn the_top_of_a_risen_block_rounds_although_the_base_is_wider() {
    let mesh = risen_block();
    closed(&mesh);
    let top = block_edges(&mesh, 0.75, 0.75);
    assert_eq!(top.len(), 4);
    let width = 0.05f32;
    let out = bevel::apply(&mesh, &selection(Mode::Edge, top.clone()), width, 1).unwrap();
    closed(&out.mesh);
    // Four chamfers along 0.5, less what two of them share at each corner.
    let removed = 2. * width * width * 0.5 - 4. * width.powi(3) / 3.;
    assert!(
        (volume(&mesh) - volume(&out.mesh) - removed).abs() < 1e-5,
        "{} {}",
        volume(&mesh) - volume(&out.mesh),
        removed
    );
    for segments in [2, 4, 8] {
        let out = bevel::apply(&mesh, &selection(Mode::Edge, top.clone()), width, segments)
            .unwrap_or_else(|e| panic!("{segments}: {e}"));
        closed(&out.mesh);
        assert!(volume(&out.mesh) < volume(&mesh));
    }
}
#[test]
fn an_upright_edge_of_a_risen_block_rounds_down_to_the_base() {
    let mesh = risen_block();
    let upright = block_edges(&mesh, 0.5, 0.75);
    assert_eq!(upright.len(), 4);
    let width = 0.05f32;
    // What an inscribed profile of each count takes from a square corner of side `width`.
    for (segments, area) in [(1u32, 0.5f32), (2, 0.292_893), (4, 0.234_633)] {
        let out = bevel::apply(
            &mesh,
            &selection(Mode::Edge, vec![upright[0]]),
            width,
            segments,
        )
        .unwrap_or_else(|e| panic!("{segments}: {e}"));
        closed(&out.mesh);
        let removed = area * width * width * 0.25;
        assert!(
            (volume(&mesh) - volume(&out.mesh) - removed).abs() < 2e-6,
            "{segments}: {} {}",
            volume(&mesh) - volume(&out.mesh),
            removed
        );
        // The base keeps its size: nothing of it was cut away.
        for (axis, limit) in [(0, 0.5), (1, 0.75), (2, 0.5)] {
            let reach = out
                .mesh
                .data()
                .vertices
                .iter()
                .map(|v| v.position[axis].abs())
                .fold(0., f32::max);
            assert!(
                (reach - limit).abs() < 1e-5,
                "{segments}: axis {axis} {reach}"
            );
        }
    }
}
#[test]
fn the_edges_of_a_risen_block_round_together() {
    let mesh = risen_block();
    let top = block_edges(&mesh, 0.75, 0.75);
    let upright = block_edges(&mesh, 0.5, 0.75);
    for count in [3, 4] {
        for segments in [1, 2, 3] {
            let mut ids = top.clone();
            ids.extend(&upright[..count]);
            let out = bevel::apply(&mesh, &selection(Mode::Edge, ids), 0.05, segments)
                .unwrap_or_else(|e| panic!("{count} upright / {segments}: {e}"));
            closed(&out.mesh);
            let lost = volume(&mesh) - volume(&out.mesh);
            assert!(lost > 0. && lost < 0.01, "{count} / {segments}: {lost}");
            let mapped = atlas::allocate(&out.mesh, &out.new_faces, [512, 512], 2).unwrap();
            assert_eq!(mapped.mesh.data().faces.len(), out.mesh.data().faces.len());
        }
    }
}
#[test]
fn a_block_risen_from_a_floor_of_squares_rounds_too() {
    // Two cuts each way leave nine squares on the top; the middle one rises.
    let mut mesh = cube();
    for axis in [0, 2] {
        let across = mesh
            .data()
            .edges
            .iter()
            .find(|e| {
                let [a, b] = e.vertices.map(|v| mesh.position(v).unwrap());
                a.y == 0.5 && b.y == 0.5 && (a[axis] - b[axis]).abs() > 0.9
            })
            .unwrap()
            .id;
        mesh = cuts::loop_cut(&mesh, across, 2, 0.).unwrap().output.mesh;
    }
    let middle = mesh
        .data()
        .faces
        .iter()
        .find(|f| {
            f.corners.iter().all(|c| {
                let p = mesh.position(c.vertex).unwrap();
                p.y == 0.5 && p.x.abs() < 0.2 && p.z.abs() < 0.2
            })
        })
        .unwrap()
        .id;
    let mesh = operations::extrude(
        &mesh,
        &selection(Mode::Face, vec![middle]),
        Vec3::new(0., 0.25, 0.),
        false,
    )
    .unwrap()
    .mesh;
    closed(&mesh);
    let upright = block_edges(&mesh, 0.5, 0.75);
    assert_eq!(upright.len(), 4);
    let width = 0.05f32;
    for (segments, area) in [(1u32, 0.5f32), (2, 0.292_893), (4, 0.234_633)] {
        let out = bevel::apply(
            &mesh,
            &selection(Mode::Edge, upright.clone()),
            width,
            segments,
        )
        .unwrap_or_else(|e| panic!("{segments}: {e}"));
        closed(&out.mesh);
        let removed = 4. * area * width * width * 0.25;
        assert!(
            (volume(&mesh) - volume(&out.mesh) - removed).abs() < 4e-6,
            "{segments}: {} {}",
            volume(&mesh) - volume(&out.mesh),
            removed
        );
    }
}
#[test]
fn the_foot_of_a_risen_block_is_refused_as_concave() {
    let mesh = risen_block();
    let foot = block_edges(&mesh, 0.5, 0.5);
    assert_eq!(foot.len(), 4);
    let error = bevel::apply(&mesh, &selection(Mode::Edge, vec![foot[0]]), 0.05, 2)
        .err()
        .unwrap();
    assert!(error.contains("côncava"), "{error}");
}
