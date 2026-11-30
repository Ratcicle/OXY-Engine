use crate::bevel_checks::{self, edge_at, volume};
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
/// Closed, oriented and of genus 0, without fins or crossing triangles, and every face flat
/// within the bevel's own tolerance: a fin folded onto its neighbour passes the first three
/// alone.
fn closed(mesh: &EditableMesh) {
    bevel_checks::clean(mesh);
}
/// [`closed`], but with `splits` pairs of floor faces that share two edges through a vertex of
/// valence 2, as the clip leaves at the foot of an upright rounded with two or more segments
/// with the edges around the top (a knot, which goes to it; mapas/estudio/arredondar/desvios.md,
/// etapa 0).
fn closed_but_split(mesh: &EditableMesh, splits: usize) {
    assert_eq!(bevel_checks::clean_but_split(mesh, 2), splits);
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
    // 0.5 rounds: its legs slide half way along the edges beside it, which are 1 long.
    for width in [0., -1., 1., 2., f32::NAN] {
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
        // The strips close the floor at its foot with one face (the clip split it in two from
        // two segments on).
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
            // One split floor at the foot of each upright from two segments on.
            closed_but_split(&out.mesh, if segments > 1 { count } else { 0 });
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
    // The clip (three edges meet at the corner): 45 % of the shortest edge around, an estimate
    // the refusal checks before it offers it, so that it says it without "other corners may
    // still limit" once it passed.
    let corner = mesh.data().vertices[0].id;
    let three: Vec<u32> = mesh
        .data()
        .edges
        .iter()
        .filter(|e| e.vertices.contains(&corner))
        .map(|e| e.id)
        .collect();
    assert_eq!(three.len(), 3);
    let refusal =
        bevel::apply_detailed(&mesh, &selection(Mode::Edge, three.clone()), 0.45, 2, None)
            .err()
            .unwrap();
    assert_eq!(
        refusal.message,
        "Largura excessiva: use no máximo 0,4499 unidade(s) nesta seleção para evitar sobreposição."
    );
    assert_eq!(refusal.fits, Some(0.4499));
    let out = bevel::apply(&mesh, &selection(Mode::Edge, three), 0.4499, 2).unwrap();
    closed(&out.mesh);
    // The strips: two opposite edges of the top face slide toward each other along its other
    // two edges, which are 1 long. The most that fits leaves the margin of ten tolerances
    // between them, and it was checked to pass.
    let top = |z: f32| edge_at(&mesh, Vec3::new(-0.5, 0.5, z), Vec3::new(0.5, 0.5, z));
    let pair = vec![top(0.5), top(-0.5)];
    let gap = 10. * 1e-5 * bevel_checks::scale(&mesh);
    let most = bevel::below((1. - gap) / 2.);
    assert_eq!(most, "0.4999");
    let refusal = bevel::apply_detailed(&mesh, &selection(Mode::Edge, pair.clone()), 0.5, 2, None)
        .err()
        .unwrap();
    assert_eq!(
        refusal.message,
        format!(
            "Largura excessiva: use no máximo {} unidade(s) nesta seleção para evitar sobreposição.",
            most.replace('.', ",")
        )
    );
    assert_eq!(refusal.fits, Some(0.4999));
    assert_eq!(refusal.clears, None);
    assert_eq!(refusal.component, Some(pair[0]));
    assert_eq!(refusal.reached_from, vec![pair[1]]);
    let out = bevel::apply(&mesh, &selection(Mode::Edge, pair), 0.4999, 2).unwrap();
    closed(&out.mesh);
}
/// A plate of `points` (x, y, corner), 0.1 thick, centred on z = 0.
fn plate(points: &[(f32, f32, bool)], segments: u32) -> EditableMesh {
    bevel_checks::plate(points, segments, 0.1)
}
#[test]
fn a_refusal_names_for_agents_the_edge_that_blocks_and_what_it_reaches() {
    // A plate 1 × 1, 0.2 thick, with a short edge at 45° on one corner. Its top edge at 0.25:
    // the leg of its top wall would slide past the bottom of the upright at its end.
    let chamfered = bevel_checks::plate(
        &[
            (0., 0., true),
            (1., 0., true),
            (1., 0.9, true),
            (0.9, 1., true),
            (0., 1., true),
        ],
        1,
        0.2,
    );
    let edge = edge_at(&chamfered, Vec3::new(0.9, 1., 0.1), Vec3::new(0., 1., 0.1));
    let one = selection(Mode::Edge, vec![edge]);
    let refusal = bevel::apply_detailed(&chamfered, &one, 0.25, 1, None)
        .err()
        .unwrap();
    assert_eq!(
        refusal.message,
        "O arredondamento alcançaria outro vértice. Reduza a largura."
    );
    assert_eq!(refusal.component, Some(edge));
    let reached = refusal.reached.unwrap();
    let bottoms = [
        bevel_checks::vertex_at(&chamfered, Vec3::new(0., 1., -0.1)),
        bevel_checks::vertex_at(&chamfered, Vec3::new(0.9, 1., -0.1)),
    ];
    assert!(bottoms.contains(&reached), "{reached}");
    // The legs may slide down the 0.2 of the upright, less the margin of ten tolerances.
    let gap = 10. * 1e-5 * bevel_checks::scale(&chamfered);
    let clears = bevel::below(0.2 - gap);
    assert_eq!(refusal.clears.as_deref(), Some(clears.as_str()));
    assert_eq!(refusal.fits, Some(clears.parse().unwrap()));
    let agent = studio::mesh::located_bevel(refusal.clone(), Mode::Edge);
    assert_eq!(
        agent,
        format!(
            "O arredondamento alcançaria outro vértice. Reduza a largura. Quem bloqueia é a \
             aresta {edge} da seleção, que alcançaria o vértice {reached}; para não alcançá-lo, \
             a largura vai até cerca de {}.",
            clears.replace('.', ",")
        )
    );
    // The width offered was checked: it rounds. The editor's card keeps the message alone.
    let out = bevel::apply(&chamfered, &one, refusal.fits.unwrap(), 1).unwrap();
    closed(&out.mesh);
    assert_eq!(
        bevel::apply(&chamfered, &one, 0.25, 1).err().unwrap(),
        refusal.message
    );
    // A C with square corners: its inner arm ends on a concave corner and steps there; the
    // inner edge between two concave corners steps at both; the two weld in the concave
    // corner between them.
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
    let inner = edge_at(&c, Vec3::new(0.6, 0.7, 0.05), Vec3::new(0.6, 0.3, 0.05));
    for (ids, widths, added) in [
        (vec![arm], vec![0.02, 0.001], (3, 2)),
        (vec![inner], vec![0.02, 0.001], (4, 3)),
        (vec![arm, inner], vec![0.02, 0.001], (4, 3)),
    ] {
        for width in widths {
            let out = bevel::apply(&c, &selection(Mode::Edge, ids.clone()), width, 1)
                .unwrap_or_else(|e| panic!("{ids:?} at {width}: {e}"));
            closed(&out.mesh);
            assert_eq!(
                bevel_checks::delta(&c, &out.mesh),
                added,
                "{ids:?} at {width}"
            );
            assert!(bevel_checks::volume64(&out.mesh) < bevel_checks::volume64(&c));
        }
    }
    // A refusal before any end names nothing.
    let refusal = bevel::apply_detailed(&c, &selection(Mode::Face, vec![]), 0.01, 1, None)
        .err()
        .unwrap();
    assert_eq!(refusal.component, None);
    assert_eq!(
        studio::mesh::located_bevel(refusal.clone(), Mode::Edge),
        refusal.message
    );
}
/// The agent's text of a refusal: without the parenthesis when the width was checked to pass,
/// with it when it is the clip's estimate, and the edge to look at when the selection is to be
/// split.
#[test]
fn the_agent_reads_where_a_refusal_is_and_what_width_passes() {
    let mut checked =
        bevel::Refusal::from("O arredondamento alcançaria outro vértice. Reduza a largura.");
    checked.component = Some(12);
    checked.reached = Some(7);
    checked.clears = Some("0.1998".into());
    checked.fits = Some(0.1998);
    assert_eq!(
        studio::mesh::located_bevel(checked.clone(), Mode::Edge),
        "O arredondamento alcançaria outro vértice. Reduza a largura. Quem bloqueia é a aresta 12 \
         da seleção, que alcançaria o vértice 7; para não alcançá-lo, a largura vai até cerca de \
         0,1998."
    );
    let mut estimate = checked;
    estimate.fits = None;
    assert_eq!(
        studio::mesh::located_bevel(estimate, Mode::Vertex),
        "O arredondamento alcançaria outro vértice. Reduza a largura. Quem bloqueia é o vértice \
         12 da seleção, que alcançaria o vértice 7; para não alcançá-lo, a largura vai até cerca \
         de 0,1998 (outras quinas ainda podem limitar)."
    );
    let mut overlap = bevel::Refusal::from(
        "Largura excessiva: use no máximo 0,4999 unidade(s) nesta seleção para evitar sobreposição.",
    );
    overlap.component = Some(3);
    overlap.reached_from = vec![9];
    overlap.fits = Some(0.4999);
    assert_eq!(
        studio::mesh::located_bevel(overlap, Mode::Edge),
        "Largura excessiva: use no máximo 0,4999 unidade(s) nesta seleção para evitar \
         sobreposição. Quem bloqueia é a aresta 3 da seleção, que alcançaria um vértice que o \
         arredondamento da aresta 9 cria."
    );
    let mut mixed = bevel::Refusal::from(
        "Esta seleção junta três ou mais arestas num canto e também passa por uma quina côncava ou por uma borda que continua quase reta. Arredonde primeiro as arestas do contorno, sem as que se cruzam nos cantos, e depois as outras, em outra operação.",
    );
    mixed.component = Some(40);
    assert_eq!(
        studio::mesh::located_bevel(mixed.clone(), Mode::Edge),
        format!("{} Quem bloqueia é a aresta 40 da seleção.", mixed.message)
    );
}
/// The clip's refusal of a width over its estimate names the selected edge or vertex whose
/// corners hold the shortest edge, which sets the width it offers for the whole selection, and
/// that edge: an agent that chamfered two loops and four edges at once read only the width.
#[test]
fn the_clip_names_the_corner_and_the_short_edge_that_limit_the_width() {
    // A plate 1 × 1, 0.2 thick, with a short edge at 45° (0.1414 long) on one corner.
    let chamfered = bevel_checks::plate(
        &[
            (0., 0., true),
            (1., 0., true),
            (1., 0.9, true),
            (0.9, 1., true),
            (0., 1., true),
        ],
        1,
        0.2,
    );
    let corner = Vec3::new(0., 0., 0.1);
    let three = vec![
        edge_at(&chamfered, corner, Vec3::new(1., 0., 0.1)),
        edge_at(&chamfered, Vec3::new(0., 1., 0.1), corner),
        edge_at(&chamfered, Vec3::new(0., 0., -0.1), corner),
    ];
    let short = edge_at(&chamfered, Vec3::new(1., 0.9, 0.1), Vec3::new(0.9, 1., 0.1));
    // Three edges at a corner go to the clip. The first stops at 0.09 (45 % of the 0.2 of the
    // upright at its corner), but the short edge, last, lets through only 45 % of itself.
    let mixed = selection(Mode::Edge, [three.clone(), vec![short]].concat());
    let refusal = bevel::apply_detailed(&chamfered, &mixed, 0.1, 2, None)
        .err()
        .unwrap();
    assert_eq!(
        refusal.message,
        "Largura excessiva: use no máximo 0,0636 unidade(s) nesta seleção para evitar \
         sobreposição."
    );
    assert_eq!(refusal.component, Some(short));
    assert_eq!(refusal.fits, Some(0.0636));
    let (edge, length) = refusal.shortest.unwrap();
    assert_eq!(edge, short);
    assert!((length - 0.1f32.hypot(0.1)).abs() < 1e-4, "{length}");
    assert_eq!(
        studio::mesh::located_bevel(refusal, Mode::Edge),
        format!(
            "Largura excessiva: use no máximo 0,0636 unidade(s) nesta seleção para evitar \
             sobreposição. Quem bloqueia é a aresta {short} da seleção, que mede 0,1414 \
             unidade(s) e é a mais curta junto dela: a largura vai até 45% dela."
        )
    );
    // The width offered was checked: it rounds the whole selection.
    closed(&bevel::apply(&chamfered, &mixed, 0.0636, 2).unwrap().mesh);
    // A vertex: the short edge beside it limits it.
    let vertex = bevel_checks::vertex_at(&chamfered, Vec3::new(1., 0.9, 0.1));
    let refusal = bevel::apply_detailed(
        &chamfered,
        &selection(Mode::Vertex, vec![vertex]),
        0.1,
        2,
        None,
    )
    .err()
    .unwrap();
    assert_eq!(refusal.component, Some(vertex));
    assert_eq!(
        studio::mesh::located_bevel(refusal, Mode::Vertex),
        format!(
            "Largura excessiva: use no máximo 0,0636 unidade(s) nesta seleção para evitar \
             sobreposição. Quem bloqueia é o vértice {vertex} \
             da seleção, limitado pela aresta {short}, a mais curta junto dele, que mede 0,1414 \
             unidade(s): a largura vai até 45% dela."
        )
    );
}
/// A vertex another selected corner makes slides along its side as the width changes, so no
/// width is offered to keep clear of it: one computed as if it stayed put was still refused.
/// Where the strips of two selected edges overlap, the width the message offers was checked.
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
                let pair = selection(Mode::Edge, vec![a, b]);
                let Err(refusal) = bevel::apply_detailed(&sliver, &pair, width, 2, None) else {
                    continue;
                };
                if refusal.reached_from.is_empty() {
                    continue;
                }
                made += 1;
                assert_eq!(refusal.reached, None);
                assert_eq!(refusal.clears, None, "[{a}, {b}] at {width}");
                if let Some(fits) = refusal.fits {
                    assert!(
                        refusal.message.contains(&format!("{fits}")),
                        "{}",
                        refusal.message
                    );
                    bevel::apply(&sliver, &pair, fits, 2)
                        .unwrap_or_else(|e| panic!("[{a}, {b}] at {fits}: {e}"));
                }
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
/// The clip reaches, at every width, a vertex as far out as the corner it rounds: the refusal
/// says no width passes and what to change, never to reduce the width, and offers none. Before
/// saying it, narrower widths were tried; where one rounds, it is offered instead, checked.
#[test]
fn a_clip_that_reaches_a_vertex_as_far_out_as_its_corner_says_no_width_passes() {
    // A plate whose top edge dips 0.0001 at x = 0.5: the selected edge from (1, 1) to the dip
    // points at (0, 1), which is a hair further out than its line, though not on it.
    let dent = plate(
        &[
            (0., 0., true),
            (1., 0., true),
            (1., 1., true),
            (0.5, 0.9999, true),
            (0., 1., true),
        ],
        2,
    );
    let corner = Vec3::new(1., 1., 0.05);
    let dip = Vec3::new(0.5, 0.9999, 0.05);
    let edge = edge_at(&dent, corner, dip);
    // Three edges at the corner (a knot, which goes to the clip) and the next one along the top.
    let knot = selection(
        Mode::Edge,
        vec![
            edge_at(&dent, Vec3::new(1., 0., 0.05), corner),
            edge,
            edge_at(&dent, Vec3::new(1., 1., -0.05), corner),
            edge_at(&dent, dip, Vec3::new(0., 1., 0.05)),
        ],
    );
    let reached = bevel_checks::vertex_at(&dent, Vec3::new(0., 1., 0.05));
    for width in [0.03, 0.002] {
        let refusal = bevel::apply_detailed(&dent, &knot, width, 2, None)
            .err()
            .unwrap();
        assert_eq!(
            refusal.message,
            "Nenhuma largura passa nesta seleção: o arredondamento de uma aresta alcançaria outro \
             vértice com qualquer largura, porque esse vértice fica tão para fora da peça quanto a \
             própria quina. Tire essa aresta da seleção, ou mova ou dissolva o vértice.",
            "{width}"
        );
        assert_eq!(
            (refusal.component, refusal.reached),
            (Some(edge), Some(reached))
        );
        assert_eq!((refusal.fits, refusal.clears.as_deref()), (None, None));
        assert_eq!(
            studio::mesh::located_bevel(refusal, Mode::Edge),
            format!(
                "Nenhuma largura passa nesta seleção: o arredondamento de uma aresta alcançaria \
                 outro vértice com qualquer largura, porque esse vértice fica tão para fora da \
                 peça quanto a própria quina. Tire essa aresta da seleção, ou mova ou dissolva o \
                 vértice. Quem bloqueia é a aresta {edge} da seleção, que alcançaria o vértice \
                 {reached}."
            )
        );
    }
    // A vertex: a corner of a plate 0.4 thick whose top bulges 0.0003 at x = 0.5, rounded with
    // 16 segments. Its planes all but face up the plate's side, where the other end of its
    // upright edge is.
    let bulge = bevel_checks::plate(
        &[
            (0., 0., true),
            (1., 0., true),
            (1., 1., true),
            (0.5, 1.0003, true),
            (0., 1., true),
        ],
        2,
        0.4,
    );
    let vertex = bevel_checks::vertex_at(&bulge, Vec3::new(0.5, 1.0003, 0.2));
    let below = bevel_checks::vertex_at(&bulge, Vec3::new(0.5, 1.0003, -0.2));
    let alone = selection(Mode::Vertex, vec![vertex]);
    for width in [0.1, 0.08] {
        let refusal = bevel::apply_detailed(&bulge, &alone, width, 16, None)
            .err()
            .unwrap();
        assert_eq!(
            studio::mesh::located_bevel(refusal.clone(), Mode::Vertex),
            format!(
                "Nenhuma largura passa nesta seleção: o arredondamento de um vértice alcançaria \
                 outro vértice com qualquer largura, porque o outro fica tão para fora da peça \
                 quanto o próprio canto. Tire da seleção o vértice que o alcança, ou mova ou \
                 dissolva o outro. Quem bloqueia é o vértice {vertex} da seleção, que alcançaria \
                 o vértice {below}."
            ),
            "{width}"
        );
        assert_eq!(refusal.fits, None);
    }
    for width in [0.04, 0.01, 0.002] {
        assert!(bevel::apply(&bulge, &alone, width, 16).is_err(), "{width}");
    }
    // Bulging 0.001, the corner's planes reach the same vertex at 0.16, but not at 0.04: the
    // refusal offers the narrower width it tried, which rounds, instead of saying none passes.
    let rounder = bevel_checks::plate(
        &[
            (0., 0., true),
            (1., 0., true),
            (1., 1., true),
            (0.5, 1.001, true),
            (0., 1., true),
        ],
        2,
        0.4,
    );
    let vertex = bevel_checks::vertex_at(&rounder, Vec3::new(0.5, 1.001, 0.2));
    let alone = selection(Mode::Vertex, vec![vertex]);
    let refusal = bevel::apply_detailed(&rounder, &alone, 0.16, 16, None)
        .err()
        .unwrap();
    assert_eq!(
        refusal.message,
        "O arredondamento alcançaria outro vértice. Reduza a largura."
    );
    let fits = refusal.fits.unwrap();
    assert_eq!(
        refusal.clears.as_deref().map(str::parse::<f32>),
        Some(Ok(fits))
    );
    assert!(fits < 0.08, "{fits}");
    closed(&bevel::apply(&rounder, &alone, fits, 16).unwrap().mesh);
}
/// The strips of two edges that overlap at the width asked, where no narrower width the search
/// tries rounds, say so and to round them apart, without claiming a width; where a narrower
/// width rounds, it is offered, checked.
#[test]
fn strips_that_overlap_at_every_width_tried_say_to_round_them_apart() {
    // A notch cut into the top of a plate: the top edge up to it and the notch's far wall, on
    // the bottom face, meet at its upper corner.
    let notch = plate(
        &[
            (0., 0., true),
            (1., 0., true),
            (1., 1., true),
            (0.5, 1., true),
            (0.5, 0.5, true),
            (0.4, 1., true),
            (0., 1., true),
        ],
        2,
    );
    let top = edge_at(&notch, Vec3::new(1., 1., 0.05), Vec3::new(0.5, 1., 0.05));
    let wall = edge_at(
        &notch,
        Vec3::new(0.5, 0.5, -0.05),
        Vec3::new(0.5, 1., -0.05),
    );
    let both = selection(Mode::Edge, vec![top, wall]);
    for width in [0.07, 0.05] {
        let refusal = bevel::apply_detailed(&notch, &both, width, 2, None)
            .err()
            .unwrap();
        assert_eq!(
            refusal.message,
            "O arredondamento de uma aresta se sobreporia ao de outra com esta largura, e nenhuma \
             largura menor experimentada passou. Arredonde essas arestas em operações separadas.",
            "{width}"
        );
        assert_eq!(refusal.fits, None);
        assert_eq!(
            studio::mesh::located_bevel(refusal, Mode::Edge),
            format!(
                "O arredondamento de uma aresta se sobreporia ao de outra com esta largura, e \
                 nenhuma largura menor experimentada passou. Arredonde essas arestas em operações \
                 separadas. Quem bloqueia é a aresta {top} da seleção, que alcançaria um vértice \
                 que o arredondamento da aresta {wall} cria."
            )
        );
    }
    // Apart, the top edge rounds; the wall's own refusal then says what it needs.
    assert!(bevel::apply(&notch, &selection(Mode::Edge, vec![top]), 0.05, 2).is_ok());
    let wall_alone = bevel::apply(&notch, &selection(Mode::Edge, vec![wall]), 0.05, 2).err();
    assert!(
        wall_alone
            .as_ref()
            .is_some_and(|e| e.contains("nem com uma menor")),
        "{wall_alone:?}"
    );
    // A kite whose top corner is all but flat: the strips' search from the least width the
    // limits let through misses the narrower widths that round, which are tried before saying
    // none passes, and the one found is offered.
    let kite = plate(
        &[
            (0., 0., true),
            (1., 0., true),
            (1., 1., true),
            (0.5, 1.0001, true),
            (0., 1., true),
        ],
        2,
    );
    let pair = selection(
        Mode::Edge,
        vec![
            edge_at(&kite, Vec3::new(1., 1., 0.05), Vec3::new(0.5, 1.0001, 0.05)),
            edge_at(
                &kite,
                Vec3::new(0., 1., -0.05),
                Vec3::new(0.5, 1.0001, -0.05),
            ),
        ],
    );
    let refusal = bevel::apply_detailed(&kite, &pair, 0.0709, 2, None)
        .err()
        .unwrap();
    assert!(
        refusal
            .message
            .starts_with("Largura excessiva: use no máximo"),
        "{}",
        refusal.message
    );
    closed(
        &bevel::apply(&kite, &pair, refusal.fits.unwrap(), 2)
            .unwrap()
            .mesh,
    );
}
