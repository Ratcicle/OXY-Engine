//! The bevel preview's time limit, and its calibration: `bevel_cost_table` prints how long
//! `bevel::apply` takes for growing selections, segment counts and pieces. Run it by hand (it
//! asserts nothing about speed), in the profile the editor is built with:
//!
//!     ./scripts/cargo.ps1 test -p oxy_core --test integration mesh_bevel_cost:: '--' --ignored --nocapture
use glam::Vec3;
use oxy_core::{
    document::Primitive,
    geometry::{
        primitives::Parameters,
        selection::{Mode, Selection},
        *,
    },
};
use std::time::Instant;

fn cylinder(sides: u32, height_divisions: u32) -> EditableMesh {
    let parameters = Parameters {
        height_divisions,
        ..Parameters::default()
    };
    primitives::generate(Primitive::Cylinder, sides, parameters).unwrap()
}

/// The edges of the top rim: both ends at the top, on the rim (not a cap's centre).
fn top_rim(mesh: &EditableMesh) -> Vec<u32> {
    let top = mesh
        .data()
        .vertices
        .iter()
        .map(|v| v.position[1])
        .fold(f32::NEG_INFINITY, f32::max);
    mesh.data()
        .edges
        .iter()
        .filter(|e| {
            e.vertices.iter().all(|&id| {
                let p = mesh.position(id).unwrap();
                (p.y - top).abs() < 1e-4 && p.x * p.x + p.z * p.z > 0.01
            })
        })
        .map(|e| e.id)
        .collect()
}

/// A cube cut `cuts` times along each axis: a grid of squares on every side.
fn dense_cube(cuts: u32) -> EditableMesh {
    let mut mesh = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
    for axis in [0, 1, 2] {
        let across = mesh
            .data()
            .edges
            .iter()
            .find(|e| {
                let [a, b] = e.vertices.map(|v| mesh.position(v).unwrap());
                (a[axis] - b[axis]).abs() > 0.9
            })
            .unwrap()
            .id;
        mesh = cuts::loop_cut(&mesh, across, cuts, 0.).unwrap().output.mesh;
    }
    mesh
}

/// How many of the cube's sides (|coordinate| = 0.5) a point lies on.
fn sides_of(p: Vec3) -> usize {
    [p.x, p.y, p.z]
        .iter()
        .filter(|c| (c.abs() - 0.5).abs() < 1e-4)
        .count()
}

/// The edges along the cube's outer edges (both ends on two of its sides).
fn cube_outline(mesh: &EditableMesh, top_only: bool) -> Vec<u32> {
    mesh.data()
        .edges
        .iter()
        .filter(|e| {
            let [a, b] = e.vertices.map(|v| mesh.position(v).unwrap());
            sides_of(a) >= 2 && sides_of(b) >= 2 && (!top_only || (a.y > 0.49 && b.y > 0.49))
        })
        .map(|e| e.id)
        .collect()
}

fn corners(mesh: &EditableMesh) -> Vec<u32> {
    mesh.data()
        .vertices
        .iter()
        .filter(|v| sides_of(Vec3::from(v.position)) == 3)
        .map(|v| v.id)
        .collect()
}

fn shortest_edge(mesh: &EditableMesh) -> f32 {
    mesh.data()
        .edges
        .iter()
        .map(|e| {
            mesh.position(e.vertices[0])
                .unwrap()
                .distance(mesh.position(e.vertices[1]).unwrap())
        })
        .fold(f32::INFINITY, f32::min)
}

/// Median milliseconds of `runs` bevels, or the refusal.
fn time(
    selection: &Selection,
    mesh: &EditableMesh,
    segments: u32,
    width: f32,
    runs: usize,
) -> String {
    let mut samples = Vec::new();
    for _ in 0..runs {
        let start = Instant::now();
        if let Err(error) = bevel::apply(mesh, selection, width, segments) {
            return format!("recusa: {error}");
        }
        samples.push(start.elapsed().as_secs_f64() * 1000.);
    }
    samples.sort_by(f64::total_cmp);
    format!("{:8.2} ms", samples[samples.len() / 2])
}

fn row(name: &str, mesh: &EditableMesh, mode: Mode, ids: &[u32], segments: u32, width: f32) {
    let s = segments as usize;
    let planes = ids.len() * if mode == Mode::Edge { s } else { s * s };
    let faces = mesh.data().faces.len();
    let work = planes * (faces + planes);
    let runs = if work > 2_000_000 { 1 } else { 3 };
    let selection = Selection {
        mode,
        ids: ids.to_vec(),
        through: false,
    };
    println!(
        "{name} | {mode:?} | {} | {segments} | {planes} | {faces} | {work} | {}",
        ids.len(),
        time(&selection, mesh, segments, width, runs)
    );
}

/// Median milliseconds of `bevel::plan` for `ids`, as the card would ask for it.
fn plan_row(name: &str, mesh: &EditableMesh, ids: &[u32], segments: u32, width: f32) {
    let selection = Selection {
        mode: Mode::Edge,
        ids: ids.to_vec(),
        through: false,
    };
    let mut samples = Vec::new();
    let mut widest = None;
    for _ in 0..3 {
        let start = Instant::now();
        widest = bevel::plan(mesh, &selection, width, segments, None)
            .ok()
            .and_then(|p| p.max_width);
        samples.push(start.elapsed().as_secs_f64() * 1000.);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{name} (plano, máx. {widest:?}) | Edge | {} | {segments} | - | {} | - | {:8.2} ms",
        ids.len(),
        mesh.data().faces.len(),
        samples[1]
    );
}

/// A rim band narrow enough not to reach the next rim vertex (the rim turns 360/sides there).
fn rim_width(sides: u32) -> f32 {
    let turn = 2. * std::f32::consts::PI / sides as f32;
    0.4 * (std::f32::consts::PI / sides as f32) * turn.sin()
}

#[test]
fn more_than_64_components_round_in_one_operation() {
    let mesh = cylinder(128, 1);
    let rim = top_rim(&mesh);
    assert_eq!(rim.len(), 128);
    let selection = Selection {
        mode: Mode::Edge,
        ids: rim,
        through: false,
    };
    let out = bevel::apply_within(
        &mesh,
        &selection,
        rim_width(128),
        1,
        Some(bevel::PREVIEW_LIMIT),
    )
    .unwrap();
    assert!(
        out.mesh
            .prepared()
            .incident_faces
            .iter()
            .all(|f| f.len() == 2)
    );
    assert!(out.new_faces.len() >= 128, "{}", out.new_faces.len());
}

#[test]
fn a_whole_rim_rounds_at_a_real_width_within_the_preview() {
    // The strips: a loop of welded corners, at a width a person would use, not one kept below
    // the turn of the rim as the clip needed.
    let mesh = cylinder(128, 1);
    let rim = top_rim(&mesh);
    assert_eq!(rim.len(), 128);
    let selection = Selection {
        mode: Mode::Edge,
        ids: rim,
        through: false,
    };
    let start = Instant::now();
    let out = bevel::apply_within(&mesh, &selection, 0.05, 3, Some(bevel::PREVIEW_LIMIT)).unwrap();
    assert!(
        start.elapsed() < bevel::PREVIEW_LIMIT,
        "{:?}",
        start.elapsed()
    );
    crate::bevel_checks::clean(&out.mesh);
    assert_eq!(crate::bevel_checks::delta(&mesh, &out.mesh), (384, 384));
}

#[test]
fn a_preview_past_its_limit_stops_with_a_refusal() {
    // eight corners at 8 segments on a cube cut 16 times each way: about 0.6 s whole
    let mesh = dense_cube(16);
    let selection = Selection {
        mode: Mode::Vertex,
        ids: corners(&mesh),
        through: false,
    };
    let width = shortest_edge(&mesh) * 0.3;
    let start = Instant::now();
    let error = bevel::apply_within(&mesh, &selection, width, 8, Some(bevel::PREVIEW_LIMIT))
        .err()
        .expect("past the limit");
    assert!(
        error.contains("mais de 0,2 s") && error.contains("interrompida"),
        "{error}"
    );
    // it stops between two cuts, not at the end
    assert!(
        start.elapsed() < bevel::PREVIEW_LIMIT * 5,
        "{:?}",
        start.elapsed()
    );
    // without a limit (an agent, a test) the same bevel completes
    let cheap = Selection {
        ids: selection.ids[..1].to_vec(),
        ..selection
    };
    assert!(bevel::apply_within(&mesh, &cheap, width, 1, None).is_ok());
}

#[test]
#[ignore = "calibration: prints timings, run by hand"]
fn bevel_cost_table() {
    use crate::bevel_checks::{edges_where, plate};
    println!("peça | modo | seleção | segmentos | planos | faces | trabalho | tempo");
    let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
    // The 12 edges meet three at each corner: knots, the clip's.
    let edges: Vec<u32> = cube.data().edges.iter().map(|e| e.id).collect();
    for segments in [1, 3, 4, 16] {
        row("cubo", &cube, Mode::Edge, &edges, segments, 0.1);
    }
    // By strips: both caps of the smooth handle (C1a′), the rim of a cylinder of 256 sides
    // (C6a), plain and dense, and the time the plan of each takes.
    let handle = plate(&crate::mesh_bevel_ends::SMOOTH_C, 3, 0.1);
    let caps = edges_where(&handle, |a, b| {
        (a.z - b.z).abs() < 1e-5 && (a.z.abs() - 0.05).abs() < 1e-5
    });
    let rim = top_rim(&cylinder(256, 1));
    let dense = cylinder(256, 128);
    let dense_rim = top_rim(&dense);
    for (name, mesh, ids, width) in [
        ("asa suave, duas tampas", &handle, &caps, 0.01),
        ("cilindro 256x1, borda", &cylinder(256, 1), &rim, 0.05),
        ("cilindro 256x128, borda", &dense, &dense_rim, 0.005),
    ] {
        for segments in [1, 3] {
            row(name, mesh, Mode::Edge, ids, segments, width);
            plan_row(name, mesh, ids, segments, width);
        }
    }
    // The clip refuses the whole front cap of the polygonal handle and the uprights of its
    // tips, and the refusal says to split it.
    let polygon = crate::mesh_bevel_ends::polygon_handle();
    let mut knot = edges_where(&polygon, |a, b| {
        (a.z - 0.05).abs() < 1e-5 && (b.z - 0.05).abs() < 1e-5
    });
    for (x, y) in [(0.37, 0.82), (0.37, 0.2), (0.37, 0.32), (0.37, 0.7)] {
        knot.push(crate::bevel_checks::edge_at(
            &polygon,
            Vec3::new(x, y, 0.05),
            Vec3::new(x, y, -0.05),
        ));
    }
    row(
        "asa poligonal, recusa mista",
        &polygon,
        Mode::Edge,
        &knot,
        2,
        0.01,
    );
    for segments in [1, 4, 8, 12, 16] {
        row("cubo", &cube, Mode::Vertex, &corners(&cube), segments, 0.1);
    }
    for cuts in [4, 16, 64] {
        let mesh = dense_cube(cuts);
        let name = format!("cubo cortado {cuts}x");
        let width = shortest_edge(&mesh) * 0.3;
        for segments in [1, 4, 8] {
            row(&name, &mesh, Mode::Vertex, &corners(&mesh), segments, width);
        }
        for top_only in [true, false] {
            let outline = cube_outline(&mesh, top_only);
            for segments in [1, 3, 8, 16] {
                row(&name, &mesh, Mode::Edge, &outline, segments, width);
            }
        }
    }
    for (sides, divisions) in [
        (32, 1),
        (64, 1),
        (128, 1),
        (256, 1),
        (64, 32),
        (256, 32),
        (256, 128),
    ] {
        let mesh = cylinder(sides, divisions);
        let rim = top_rim(&mesh);
        assert_eq!(rim.len(), sides as usize, "{sides} sides");
        let name = format!("cilindro {sides}x{divisions}");
        let width = rim_width(sides);
        for take in [16, 64, 128, 256] {
            if take > rim.len() {
                continue;
            }
            for segments in [1, 3, 8, 16] {
                row(&name, &mesh, Mode::Edge, &rim[..take], segments, width);
            }
        }
    }
}
