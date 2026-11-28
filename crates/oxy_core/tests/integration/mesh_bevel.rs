use glam::Vec3;
use oxy_core::{
    document::Primitive,
    geometry::{
        primitives::Parameters,
        selection::{Mode, Selection},
        *,
    },
    studio,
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
#[test]
fn the_width_a_refusal_offers_is_below_the_limit() {
    // f32 rounds 0.02 and 0.45 just under themselves: four decimals would round them back up.
    assert_eq!(bevel::below(0.02), "0.0199");
    assert_eq!(bevel::below(0.45), "0.4499");
    assert_eq!(bevel::below(0.00005), "0.00004");
    let mesh = cube();
    let edge = mesh.data().edges[0].id;
    let error = bevel::apply(&mesh, &selection(Mode::Edge, vec![edge]), 0.45, 2)
        .err()
        .unwrap();
    assert_eq!(
        error,
        "Largura excessiva: use no máximo 0.4499 unidade(s) nesta seleção para evitar sobreposição; outras quinas ainda podem limitar."
    );
    let offered = bevel::apply(&mesh, &selection(Mode::Edge, vec![edge]), 0.4499, 2);
    let offered = offered.err();
    assert!(
        offered
            .as_ref()
            .is_none_or(|e| !e.starts_with("Largura excessiva")),
        "{offered:?}"
    );
}
/// A plate of `points` (x, y, corner), 0.1 thick, centred on z = 0.
fn plate(points: &[(f32, f32, bool)], segments: u32) -> EditableMesh {
    use glam::{Mat4, Vec2};
    use oxy_core::geometry::curve::{self, Curve, Fill, Plate, Point, Shape, Side};
    let curve = Curve {
        points: points
            .iter()
            .map(|&(x, y, corner)| Point {
                at: Vec2::new(x, y),
                corner,
            })
            .collect(),
        closed: true,
        segments,
        mirror: None,
    };
    let shape = Shape::Plate(Plate {
        thickness: 0.1,
        side: Side::Center,
        smooth_walls: true,
        fill: Fill::Single,
    });
    curve::build(&curve, &shape, Mat4::IDENTITY).unwrap().mesh
}
/// The edge between the vertices at `a` and `b`.
fn edge_at(mesh: &EditableMesh, a: Vec3, b: Vec3) -> u32 {
    let near = |id: u32, p: Vec3| mesh.position(id).unwrap().distance(p) < 1e-4;
    mesh.data()
        .edges
        .iter()
        .find(|e| {
            (near(e.vertices[0], a) && near(e.vertices[1], b))
                || (near(e.vertices[0], b) && near(e.vertices[1], a))
        })
        .unwrap()
        .id
}
#[test]
fn a_refusal_names_for_agents_the_edge_that_blocks_and_what_it_reaches() {
    // The handle of a mug, a C with smooth arcs, as an agent drew it.
    let handle = plate(
        &[
            (0.37, 0.82, true),
            (0.55, 0.8, false),
            (0.65, 0.62, false),
            (0.65, 0.4, false),
            (0.55, 0.22, false),
            (0.37, 0.2, true),
            (0.37, 0.32, true),
            (0.5, 0.34, false),
            (0.54, 0.45, false),
            (0.54, 0.57, false),
            (0.5, 0.68, false),
            (0.37, 0.7, true),
        ],
        2,
    );
    // A cap edge from the bottom tip along the outer arc reaches a vertex of the arc.
    let tip = Vec3::new(0.37, 0.2, 0.05);
    let edge = handle
        .data()
        .edges
        .iter()
        .find(|e| {
            let [a, b] = e.vertices.map(|v| handle.position(v).unwrap());
            (a.distance(tip) < 1e-4 && b.x > 0.45 && (b.z - 0.05).abs() < 1e-4)
                || (b.distance(tip) < 1e-4 && a.x > 0.45 && (a.z - 0.05).abs() < 1e-4)
        })
        .unwrap()
        .id;
    let one = selection(Mode::Edge, vec![edge]);
    let refusal = bevel::apply_detailed(&handle, &one, 0.02, 1, None)
        .err()
        .unwrap();
    assert_eq!(
        refusal.message,
        "O arredondamento alcançaria outro vértice. Reduza a largura."
    );
    assert_eq!(refusal.component, Some(edge));
    let reached = refusal.reached.unwrap();
    assert!(handle.position(reached).is_some());
    assert_eq!(refusal.clears.as_deref(), Some("0.0180"));
    let agent = studio::mesh::located_bevel(refusal.clone(), Mode::Edge);
    assert_eq!(
        agent,
        format!(
            "O arredondamento alcançaria outro vértice. Reduza a largura. Quem bloqueia é a \
             aresta {edge} da seleção, que alcançaria o vértice {reached}; para não alcançá-lo, \
             a largura vai até cerca de 0.0180 (outras quinas ainda podem limitar)."
        )
    );
    // The width offered clears it; the editor's card keeps the message without numbers.
    bevel::apply(&handle, &one, 0.018, 1).unwrap();
    assert_eq!(
        bevel::apply(&handle, &one, 0.02, 1).err().unwrap(),
        refusal.message
    );
    // A cap edge of the C ending where the outline turns in: no width rounds it, and the
    // faces around are flat, so the refusal says the corner, not the faces.
    let c = plate(
        &[
            (0.38, 0.2, true),
            (0.7, 0.2, true),
            (0.7, 0.8, true),
            (0.38, 0.8, true),
            (0.38, 0.7, true),
            (0.6, 0.7, true),
            (0.6, 0.3, true),
            (0.38, 0.3, true),
        ],
        1,
    );
    let arm = edge_at(&c, Vec3::new(0.38, 0.7, 0.05), Vec3::new(0.6, 0.7, 0.05));
    for width in [0.02, 0.001] {
        let refusal = bevel::apply_detailed(&c, &selection(Mode::Edge, vec![arm]), width, 1, None)
            .err()
            .unwrap();
        assert_eq!(
            refusal.message,
            "O arredondamento termina numa quina côncava do contorno, onde a junção não ficaria plana. Arredonde arestas cujas pontas sejam quinas convexas."
        );
        assert_eq!(
            studio::mesh::located_bevel(refusal, Mode::Edge),
            format!(
                "O arredondamento termina numa quina côncava do contorno, onde a junção não \
                 ficaria plana. Arredonde arestas cujas pontas sejam quinas convexas. Quem \
                 bloqueia é a aresta {arm} da seleção."
            )
        );
    }
    // Between two inner corners the profile has no closed border: the agent learns which edge.
    let inner = edge_at(&c, Vec3::new(0.6, 0.7, 0.05), Vec3::new(0.6, 0.3, 0.05));
    let refusal =
        bevel::apply_detailed(&c, &selection(Mode::Edge, vec![arm, inner]), 0.01, 1, None)
            .err()
            .unwrap();
    assert!(refusal.component.is_some_and(|c| [arm, inner].contains(&c)));
    let alone = bevel::apply_detailed(&c, &selection(Mode::Edge, vec![inner]), 0.01, 1, None)
        .err()
        .unwrap();
    assert_eq!(
        studio::mesh::located_bevel(alone.clone(), Mode::Edge),
        format!(
            "{} Quem bloqueia é a aresta {inner} da seleção.",
            alone.message
        )
    );
    assert!(
        alone
            .message
            .starts_with("O perfil não formou uma borda fechada")
    );
    // A refusal before any plane names nothing.
    let refusal = bevel::apply_detailed(&c, &selection(Mode::Face, vec![]), 0.01, 1, None)
        .err()
        .unwrap();
    assert_eq!(refusal.component, None);
    assert_eq!(
        studio::mesh::located_bevel(refusal.clone(), Mode::Edge),
        refusal.message
    );
}
/// A vertex another selected corner makes slides along its side as the width changes, so no
/// width is offered to keep clear of it: one computed as if it stayed put was still refused.
#[test]
fn no_width_is_offered_to_clear_a_vertex_the_bevel_makes() {
    let sliver = plate(
        &[
            (0., 0., true),
            (1., 0., true),
            (0.55, 0.02, true),
            (0.45, 0.02, true),
        ],
        2,
    );
    let edges: Vec<u32> = sliver.data().edges.iter().map(|e| e.id).collect();
    let mut made = 0;
    for &a in &edges {
        for &b in &edges {
            if a == b {
                continue;
            }
            for width in [0.018, 0.032] {
                let Err(refusal) = bevel::apply_detailed(
                    &sliver,
                    &selection(Mode::Edge, vec![a, b]),
                    width,
                    2,
                    None,
                ) else {
                    continue;
                };
                if refusal.reached_from.is_empty() {
                    continue;
                }
                made += 1;
                assert_eq!(refusal.reached, None);
                assert_eq!(refusal.clears, None, "[{a}, {b}] at {width}");
                let agent = studio::mesh::located_bevel(refusal, Mode::Edge);
                assert!(
                    agent.contains("cria") && !agent.contains("largura vai até"),
                    "{agent}"
                );
            }
        }
    }
    assert!(
        made > 0,
        "two selected corners meet somewhere on the sliver"
    );
}
