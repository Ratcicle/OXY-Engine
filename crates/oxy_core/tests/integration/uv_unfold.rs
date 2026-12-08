//! Unfolding by hinges: neighbours turned about their shared edge into the plane of their
//! island, and the automatic layout that stays as it was.
use glam::{DVec2, Vec2, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        ComponentId, Corner, EditableMesh, MeshData, atlas, operations,
        primitives::{self, Parameters},
        selection::{Mode, Selection},
        uv,
    },
};
use std::time::{Duration, Instant};

fn shape(primitive: Primitive) -> EditableMesh {
    primitives::generate(
        primitive,
        primitives::default_segments(primitive),
        Parameters::for_primitive(primitive),
    )
    .unwrap()
}

fn face_ids(mesh: &EditableMesh) -> Vec<ComponentId> {
    mesh.data().faces.iter().map(|face| face.id).collect()
}

/// A hash of the exact bits of every corner UV, face after face: FNV-1a over the bits.
fn uv_bits(mesh: &EditableMesh) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for corner in mesh.data().faces.iter().flat_map(|face| &face.corners) {
        for value in corner.uv {
            for byte in value.to_bits().to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    hash
}

/// A cube whose top was pulled up, its new walls in cells of their own.
fn extruded() -> (EditableMesh, Vec<ComponentId>) {
    let cube = shape(Primitive::Cube);
    let top = face_ids(&cube)[4];
    let pulled = operations::extrude(
        &cube,
        &Selection {
            mode: Mode::Face,
            ids: vec![top],
            through: false,
        },
        Vec3::Y * 0.5,
        false,
    )
    .unwrap();
    let placed = atlas::allocate(&pulled.mesh, &pulled.new_faces, [256, 256], 2).unwrap();
    (placed.mesh, pulled.new_faces)
}

fn ball() -> EditableMesh {
    primitives::generate(
        Primitive::Icosphere,
        8,
        Parameters {
            subdivisions: 3,
            ..Default::default()
        },
    )
    .unwrap()
}

/// A prism of twelve uneven sides, its upper half leaning, with a lid: its ring has corners
/// a decimal number places exactly as the compiler reads it, with no sine nor cosine.
fn prism() -> EditableMesh {
    const RING: [[f32; 2]; 12] = [
        [1., 0.],
        [0.8, 0.6],
        [0.6, 0.8],
        [0., 1.],
        [-0.6, 0.8],
        [-0.8, 0.6],
        [-1., 0.],
        [-0.8, -0.6],
        [-0.6, -0.8],
        [0., -1.],
        [0.6, -0.8],
        [0.8, -0.6],
    ];
    let mut points = Vec::new();
    for height in [0., 0.5, 1.25] {
        for [x, z] in RING {
            points.push([x * 0.5, height, z * 0.5 + height * 0.25]);
        }
    }
    let mut faces = Vec::new();
    for row in 0..2 {
        for step in 0..12 {
            let next = (step + 1) % 12;
            faces.push(vec![
                row * 12 + next,
                row * 12 + step,
                (row + 1) * 12 + step,
                (row + 1) * 12 + next,
            ]);
        }
    }
    faces.push((24..36).collect());
    piece(&points, &faces)
}

#[test]
fn auto_layout_lays_out_bit_for_bit_as_before_the_unfold() {
    // Captured from the automatic layout as it was before the unfold came (commit e0d97d8):
    // the Auto UV button and the `auto` of agents give these exact bits, and the density.
    // The pieces are made without sines and cosines, whose last bit may differ from one
    // system library to another: only sums, products and square roots.
    let cube = shape(Primitive::Cube);
    let (piece, walls) = extruded();
    let ball = ball();
    let prism = prism();
    let half: Vec<ComponentId> = face_ids(&ball).into_iter().step_by(2).collect();
    // The case, the piece, the faces, the image, the density asked for, and the bits of the
    // UVs and of the density laid out.
    #[allow(clippy::type_complexity)]
    let cases: [(
        &str,
        &EditableMesh,
        Vec<ComponentId>,
        [u32; 2],
        Option<f32>,
        u64,
        u32,
    ); 6] = [
        (
            "cube",
            &cube,
            face_ids(&cube),
            [256, 256],
            None,
            0xbf83_7d01_96db_46a9,
            0x4298_60bb,
        ),
        (
            "extruded walls",
            &piece,
            walls,
            [512, 512],
            None,
            0xe043_c2a2_fbca_4fbd,
            0x42d1_05ec,
        ),
        (
            "extruded whole",
            &piece,
            face_ids(&piece),
            [512, 512],
            Some(40.),
            0x1ee8_3b3b_4dc0_0c89,
            0x4220_0000,
        ),
        (
            "ball",
            &ball,
            face_ids(&ball),
            [512, 512],
            None,
            0x5975_a57f_d217_4883,
            0x4323_e071,
        ),
        (
            "half a ball",
            &ball,
            half,
            [256, 256],
            None,
            0xe311_80ca_0ac8_f38b,
            0x4271_65b9,
        ),
        (
            "prism",
            &prism,
            face_ids(&prism),
            [256, 128],
            None,
            0xe7cc_216f_5941_458d,
            0x423a_1753,
        ),
    ];
    for (name, mesh, faces, size, density, bits, density_bits) in cases {
        let laid = uv::auto_layout(mesh, &faces, size, density).unwrap();
        assert_eq!(
            (uv_bits(&laid.mesh), laid.density.to_bits()),
            (bits, density_bits),
            "{name}"
        );
    }
}

/// A piece of the faces `faces`, each a list of places in `points`, without UVs.
fn piece(points: &[[f32; 3]], faces: &[Vec<usize>]) -> EditableMesh {
    let mut data = MeshData::default();
    let ids: Vec<ComponentId> = points
        .iter()
        .map(|at| data.add_vertex(Vec3::from(*at)).unwrap())
        .collect();
    for face in faces {
        let corners = face
            .iter()
            .map(|at| Corner {
                vertex: ids[*at],
                uv: [0., 0.],
                normal: None,
            })
            .collect();
        data.add_face(corners).unwrap();
    }
    data.complete_edges().unwrap();
    EditableMesh::new(data).unwrap()
}

/// The UV of each corner of `face` on an image of `size`, in pixels.
fn corners(mesh: &EditableMesh, face: ComponentId, size: [u32; 2]) -> Vec<DVec2> {
    let scale = DVec2::new(f64::from(size[0]), f64::from(size[1]));
    mesh.face(face)
        .unwrap()
        .corners
        .iter()
        .map(|corner| Vec2::from(corner.uv).as_dvec2() * scale)
        .collect()
}

/// The size of each island on an image of `size`, in pixels, in the order of the islands.
fn island_sizes(mesh: &EditableMesh, size: [u32; 2]) -> Vec<DVec2> {
    let scale = DVec2::new(f64::from(size[0]), f64::from(size[1]));
    uv::islands(mesh)
        .iter()
        .map(|island| island.bounds.size().as_dvec2() * scale)
        .collect()
}

/// An unfolding that worked, checked: only UVs changed, as many islands on the image as it
/// says, no face on another, of its island or another, and every seam asked for apart.
#[track_caller]
fn unfolded(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    size: [u32; 2],
    density: Option<f32>,
    angle: f64,
    seams: &[ComponentId],
) -> uv::Unfolded {
    let result = uv::unfold_layout(mesh, faces, size, density, angle, seams).unwrap();
    let after = &result.layout.mesh;
    let (old, new) = (mesh.data(), after.data());
    assert_eq!((&old.vertices, &old.edges), (&new.vertices, &new.edges));
    let islands = uv::islands(after)
        .into_iter()
        .filter(|island| island.faces.iter().any(|face| faces.contains(face)))
        .count();
    assert_eq!(islands, result.islands);
    assert_eq!(uv::overlaps_within_islands(after, size).unwrap(), []);
    assert_eq!(uv::overlapping_faces(after, size).unwrap(), []);
    let apart = uv::seams(after, faces);
    let prepared = mesh.prepared();
    for seam in seams {
        let between = prepared.incident_faces[prepared.edges[seam]]
            .iter()
            .all(|(face, _)| faces.contains(&mesh.data().faces[*face].id));
        assert!(
            !between || apart.contains(seam),
            "the seam {seam} is joined"
        );
    }
    result
}

fn normal(mesh: &EditableMesh, face: ComponentId) -> Vec3 {
    let prepared = mesh.prepared();
    prepared.face_normals[prepared.faces[&face]]
}

#[test]
fn a_strip_bent_a_little_at_each_edge_unrolls_straight_at_its_real_size() {
    // A wall that turns 5°, 10°, 3° and 8° along its length, its parts of different widths.
    let widths = [0.5f32, 1., 0.75, 0.25, 1.25];
    let turns = [0f32, 5., 10., 3., 8.];
    let mut along = vec![Vec3::ZERO];
    let (mut at, mut heading) = (Vec3::ZERO, 0f32);
    for (width, turn) in widths.iter().zip(turns) {
        heading += turn.to_radians();
        at += Vec3::new(heading.cos(), 0., heading.sin()) * *width;
        along.push(at);
    }
    let mut points: Vec<[f32; 3]> = along.iter().map(|at| at.to_array()).collect();
    points.extend(along.iter().map(|at| (*at + Vec3::Y * 0.5).to_array()));
    let n = along.len();
    let faces: Vec<Vec<usize>> = (0..widths.len())
        .map(|k| vec![k, k + 1, n + k + 1, n + k])
        .collect();
    let wall = piece(&points, &faces);
    let ids = face_ids(&wall);
    let size = [128, 128];
    let result = unfolded(&wall, &ids, size, Some(16.), 40., &[]);
    assert_eq!((result.islands, result.free_edges), (1, 4));
    assert_eq!(result.layout.density, 16.);
    // Every side at its real length, the bottom on one row of the image and the top on another.
    let mut bottom = Vec::new();
    let mut top = Vec::new();
    for (face, width) in ids.iter().zip(widths) {
        let at = corners(&result.layout.mesh, *face, size);
        let sides: Vec<f64> = (0..4).map(|i| at[i].distance(at[(i + 1) % 4])).collect();
        let real = [width * 16., 8., width * 16., 8.];
        for (side, real) in sides.iter().zip(real) {
            assert!((side - f64::from(real)).abs() < 1e-3, "{sides:?} {real}");
        }
        bottom.extend([at[0].y, at[1].y]);
        top.extend([at[2].y, at[3].y]);
    }
    assert!(
        bottom.iter().all(|y| (y - bottom[0]).abs() < 1e-4),
        "{bottom:?}"
    );
    assert!(top.iter().all(|y| (y - top[0]).abs() < 1e-4), "{top:?}");
    assert!((bottom[0] - top[0]).abs() > 7.999);
    // As long as the five widths together.
    let sizes = island_sizes(&result.layout.mesh, size);
    assert!(
        (sizes[0] - DVec2::new(60., 8.)).abs().max_element() < 1e-3,
        "{sizes:?}"
    );
    // Below the angle of one of the turns, the strip opens there.
    let result = unfolded(&wall, &ids, size, Some(16.), 9., &[]);
    assert_eq!(result.islands, 2);
}

#[test]
fn the_wall_of_a_cylinder_opens_along_one_line() {
    let cylinder = primitives::generate(
        Primitive::Cylinder,
        16,
        Parameters::for_primitive(Primitive::Cylinder),
    )
    .unwrap();
    let all = face_ids(&cylinder);
    let walls: Vec<ComponentId> = all
        .iter()
        .copied()
        .filter(|face| normal(&cylinder, *face).y.abs() < 0.5)
        .collect();
    assert_eq!(walls.len(), 16);
    let size = [256, 256];
    let result = unfolded(&cylinder, &walls, size, Some(16.), 40., &[]);
    assert_eq!(result.islands, 1);
    // One cut, from the top to the bottom, between the last wall laid and the first.
    let cut = uv::seams(&result.layout.mesh, &walls);
    assert_eq!(cut.len(), 1);
    let [a, b] = cylinder.edge(cut[0]).unwrap().vertices;
    let (a, b) = (cylinder.position(a).unwrap(), cylinder.position(b).unwrap());
    assert!((a.x - b.x).abs() < 1e-6 && (a.z - b.z).abs() < 1e-6);
    // Around as long as the sixteen walls and as tall as one.
    let around = 16. * (std::f64::consts::PI / 16.).sin() * 16.;
    let sizes = island_sizes(&result.layout.mesh, size);
    assert!((sizes[0].x - around).abs() < 1e-3, "{sizes:?} {around}");
    assert!((sizes[0].y - 16.).abs() < 1e-3, "{sizes:?}");
    // With the two ends, which turn 90° from the wall: an island each.
    let result = unfolded(&cylinder, &all, size, Some(16.), 40., &[]);
    assert_eq!(result.islands, 1 + all.len() - walls.len());
    // Eight sides turn 45° at each edge: apart at 40°, one piece at 45°.
    let prism = shape(Primitive::Cylinder);
    let walls: Vec<ComponentId> = face_ids(&prism)
        .into_iter()
        .filter(|face| normal(&prism, *face).y.abs() < 0.5)
        .collect();
    assert_eq!(walls.len(), 8);
    assert_eq!(unfolded(&prism, &walls, size, None, 40., &[]).islands, 8);
    assert_eq!(unfolded(&prism, &walls, size, None, 45., &[]).islands, 1);
}

#[test]
fn a_cone_closes_with_one_cut_and_a_fan_that_would_wrap_is_split() {
    let cone = primitives::generate(
        Primitive::Cone,
        16,
        Parameters::for_primitive(Primitive::Cone),
    )
    .unwrap();
    let sides: Vec<ComponentId> = face_ids(&cone)
        .into_iter()
        .filter(|face| normal(&cone, *face).y > 0.1)
        .collect();
    assert_eq!(sides.len(), 16);
    let size = [256, 256];
    let result = unfolded(&cone, &sides, size, Some(32.), 40., &[]);
    assert_eq!(result.islands, 1);
    assert_eq!(uv::seams(&result.layout.mesh, &sides).len(), 1);
    // Twelve triangles around a point, their outer corners up and down by turns: more than a
    // whole turn around it. Unfolded whole, the last would lie on the first; the overlap test
    // splits it, and no face of an island lies on another.
    let mut points = vec![[0., 0., 0.]];
    for step in 0..12 {
        let turn = step as f32 * std::f32::consts::TAU / 12.;
        let height = if step % 2 == 0 { 0.6 } else { -0.6 };
        points.push([turn.cos(), height, turn.sin()]);
    }
    let faces: Vec<Vec<usize>> = (0..12)
        .map(|step| vec![0, 1 + (step + 1) % 12, 1 + step])
        .collect();
    let fan = piece(&points, &faces);
    let ids = face_ids(&fan);
    for angle in [90., 180.] {
        let result = unfolded(&fan, &ids, size, Some(32.), angle, &[]);
        assert!(result.islands >= 2, "{angle}: {}", result.islands);
    }
}

#[test]
fn a_face_that_faces_the_other_way_starts_an_island_of_its_own() {
    let points = [
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 0., 1.],
        [0., 0., 1.],
        [2., 0., 0.],
        [2., 0., 1.],
    ];
    let size = [64, 64];
    // Along the shared edge the second face runs the other way, as neighbours do.
    let both = piece(&points, &[vec![0, 1, 2, 3], vec![1, 4, 5, 2]]);
    let result = unfolded(&both, &face_ids(&both), size, Some(16.), 0., &[]);
    assert_eq!(result.islands, 1);
    // The same way: its front is the other side, and unfolded it would lie mirrored.
    let flipped = piece(&points, &[vec![0, 1, 2, 3], vec![2, 5, 4, 1]]);
    for angle in [0., 90., 180.] {
        let result = unfolded(&flipped, &face_ids(&flipped), size, Some(16.), angle, &[]);
        assert_eq!(result.islands, 2, "{angle}");
    }
}

/// The direction of the side from the corner `from` to the next one of `face`, on the image.
fn side(mesh: &EditableMesh, face: ComponentId, from: usize, size: [u32; 2]) -> DVec2 {
    let corners = corners(mesh, face, size);
    (corners[(from + 1) % corners.len()] - corners[from]).normalize()
}

#[test]
fn an_island_stands_as_its_largest_face_does() {
    // A small wall first, and a large face hinged to it across a slanted edge, bent 30°: laid
    // in the frame of the small one, the large one would come out slanted on the image.
    let bend = 30f32.to_radians();
    let away = (Vec3::new(1., -1., 0.).normalize() * bend.cos() + Vec3::Z * bend.sin()) * 2.;
    let points = [
        [0., 0., 0.],
        [1., 1., 0.],
        [0., 0.3, 0.],
        away.into(),
        (Vec3::new(1., 1., 0.) + away).into(),
    ];
    let mesh = piece(&points, &[vec![0, 1, 2], vec![1, 0, 3, 4]]);
    let [small, large] = face_ids(&mesh)[..] else {
        panic!("two faces")
    };
    let size = [256, 256];
    let result = unfolded(&mesh, &[small, large], size, Some(32.), 40., &[]);
    assert_eq!(result.islands, 1);
    let after = &result.layout.mesh;
    // Every side of the large face runs as Auto UV lays that face alone: its slanted sides
    // are as slanted, its upright ones upright.
    let alone = uv::auto_layout(&mesh, &[large], size, Some(32.))
        .unwrap()
        .mesh;
    for corner in 0..4 {
        let (laid, own) = (
            side(after, large, corner, size),
            side(&alone, large, corner, size),
        );
        assert!(laid.distance(own) < 1e-4, "{corner}: {laid} {own}");
    }
    // The small face goes along, turned: no longer as Auto UV lays it alone.
    let alone = uv::auto_layout(&mesh, &[small], size, Some(32.))
        .unwrap()
        .mesh;
    let (laid, own) = (side(after, small, 0, size), side(&alone, small, 0, size));
    assert!(laid.angle_to(own).abs() > 1f64.to_radians(), "{laid} {own}");
    // Both still at their real size: the shared edge is as long as on the piece.
    let shared = (corners(after, large, size)[0] - corners(after, large, size)[1]).length();
    assert!((shared - 32. * 2f64.sqrt()).abs() < 1e-3, "{shared}");
    // Named in another order, the same bits.
    let again = unfolded(&mesh, &[large, small], size, Some(32.), 40., &[]);
    assert_eq!(uv_bits(&again.layout.mesh), uv_bits(after));
}

#[test]
fn the_default_angle_joins_ten_sides_and_keeps_45_degree_chamfers_apart() {
    let size = [512, 512];
    let walls = |sides: u32| {
        let mesh = primitives::generate(
            Primitive::Cylinder,
            sides,
            Parameters::for_primitive(Primitive::Cylinder),
        )
        .unwrap();
        let walls: Vec<ComponentId> = face_ids(&mesh)
            .into_iter()
            .filter(|face| normal(&mesh, *face).y.abs() < 0.5)
            .collect();
        unfolded(&mesh, &walls, size, None, uv::UNFOLD_ANGLE, &[]).islands
    };
    // Ten sides bend 36° at each edge, nine 40° and eight (the default Cylinder) 45°.
    assert_eq!(uv::UNFOLD_ANGLE, 36.);
    assert_eq!(walls(16), 1);
    assert_eq!(walls(10), 1);
    assert_eq!(walls(9), 9);
    assert_eq!(walls(8), 8);
    // A box edge rounded in two segments bends 45° twice: the chamfer stays apart.
    let rounded = piece(
        &[
            [0., 0., 0.],
            [0., 0., 1.],
            [1., 0., 1.],
            [1., 0., 0.],
            [1.5, 0.5, 1.],
            [1.5, 0.5, 0.],
            [1.5, 1.5, 1.],
            [1.5, 1.5, 0.],
        ],
        &[vec![0, 1, 2, 3], vec![3, 2, 4, 5], vec![5, 4, 6, 7]],
    );
    let all = face_ids(&rounded);
    assert_eq!(
        unfolded(&rounded, &all, size, Some(32.), uv::UNFOLD_ANGLE, &[]).islands,
        3
    );
    assert_eq!(
        unfolded(&rounded, &all, size, Some(32.), 45., &[]).islands,
        1
    );
}

/// The edges of a flat sheet on the line x = 0.
fn middle_line(sheet: &EditableMesh) -> Vec<ComponentId> {
    sheet
        .data()
        .edges
        .iter()
        .filter(|edge| {
            edge.vertices
                .iter()
                .all(|vertex| sheet.position(*vertex).unwrap().x.abs() < 1e-6)
        })
        .map(|edge| edge.id)
        .collect()
}

#[test]
fn seams_are_never_crossed_nor_closed() {
    let sheet = primitives::generate(
        Primitive::Plane,
        8,
        Parameters {
            plane_divisions: [4, 4],
            ..Default::default()
        },
    )
    .unwrap();
    let faces = face_ids(&sheet);
    let size = [128, 128];
    let whole = unfolded(&sheet, &faces, size, Some(16.), 0., &[]);
    assert_eq!((whole.islands, whole.free_edges), (1, 24));
    // A line across the sheet of one unit cuts it in two halves.
    let line = middle_line(&sheet);
    assert_eq!(line.len(), 4);
    let halves = unfolded(&sheet, &faces, size, Some(16.), 0., &line);
    assert_eq!((halves.islands, halves.free_edges), (2, 20));
    for at in island_sizes(&halves.layout.mesh, size) {
        let mut sides = [at.x, at.y];
        sides.sort_by(f64::total_cmp);
        assert!(
            (sides[0] - 8.).abs() < 1e-3 && (sides[1] - 16.).abs() < 1e-3,
            "{sides:?}"
        );
    }
    // One seam inside the sheet: the face past it would close it, so it stays apart.
    let one = unfolded(&sheet, &faces, size, Some(16.), 180., &line[1..2]);
    assert_eq!(one.islands, 2);
    let islands = uv::islands(&one.layout.mesh);
    assert_eq!(
        islands.iter().map(|island| island.faces.len()).min(),
        Some(1)
    );
    // The splits the UVs already have, kept as seams. The atlas of a cube keeps some edges
    // apart; after the automatic layout every face is apart and nothing is left to join.
    let cube = shape(Primitive::Cube);
    let cube_faces = face_ids(&cube);
    let apart = uv::seams(&cube, &cube_faces);
    assert!(!apart.is_empty() && apart.len() < 12, "{}", apart.len());
    let kept = unfolded(&cube, &cube_faces, [256, 256], None, 180., &apart);
    assert_eq!(kept.free_edges, 12 - apart.len());
    let laid = uv::auto_layout(&cube, &cube_faces, [256, 256], None)
        .unwrap()
        .mesh;
    let apart = uv::seams(&laid, &cube_faces);
    assert_eq!(apart.len(), 12);
    let kept = unfolded(&laid, &cube_faces, [256, 256], None, 180., &apart);
    assert_eq!((kept.free_edges, kept.islands), (0, 6));
}

#[test]
fn at_zero_degrees_only_neighbours_on_one_plane_join() {
    // Two squares bent at their shared edge.
    let bent = |degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        piece(
            &[
                [0., 0., 0.],
                [1., 0., 0.],
                [1., 0., 1.],
                [0., 0., 1.],
                [1. + cos, sin, 0.],
                [1. + cos, sin, 1.],
            ],
            &[vec![0, 1, 2, 3], vec![1, 4, 5, 2]],
        )
    };
    let islands = |degrees: f32, angle: f64| {
        let piece = bent(degrees);
        unfolded(&piece, &face_ids(&piece), [64, 64], Some(16.), angle, &[]).islands
    };
    // Under a degree is one plane, as the automatic layout takes it.
    assert_eq!(islands(0., 0.), 1);
    assert_eq!(islands(0.5, 0.), 1);
    assert_eq!(islands(2., 0.), 2);
    assert_eq!(islands(2., 1.5), 2);
    assert_eq!(islands(2., 2.5), 1);
    assert_eq!(islands(30., 40.), 1);
    // On a cylinder of sixteen sides, every wall alone at 0°.
    let cylinder = primitives::generate(
        Primitive::Cylinder,
        16,
        Parameters::for_primitive(Primitive::Cylinder),
    )
    .unwrap();
    let faces = face_ids(&cylinder);
    let result = unfolded(&cylinder, &faces, [256, 256], None, 0., &[]);
    assert_eq!(result.islands, faces.len());
}

#[test]
fn a_cube_comes_out_in_six_faces_below_90_degrees_and_as_a_cross_at_90() {
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    let size = [256, 256];
    // Each edge of a cube turns 90°: at 40° or 60° no two faces join, and every face is laid
    // out alone, as the automatic layout lays it, to the bit.
    let auto = uv::auto_layout(&cube, &faces, size, None).unwrap();
    for angle in [0., 40., 60., 89.] {
        let result = unfolded(&cube, &faces, size, None, angle, &[]);
        assert_eq!(result.islands, 6, "{angle}");
        assert_eq!(uv_bits(&result.layout.mesh), uv_bits(&auto.mesh), "{angle}");
        assert_eq!(result.layout.density, auto.density);
    }
    // At 90° the first face takes its four neighbours, and the last joins the end of one arm:
    // a cross of three faces by four.
    let result = unfolded(&cube, &faces, size, Some(16.), 90., &[]);
    assert_eq!(result.islands, 1);
    let sizes = island_sizes(&result.layout.mesh, size);
    let mut sides = [sizes[0].x, sizes[0].y];
    sides.sort_by(f64::total_cmp);
    assert!(
        (sides[0] - 48.).abs() < 1e-3 && (sides[1] - 64.).abs() < 1e-3,
        "{sides:?}"
    );
}

#[test]
fn the_same_piece_unfolds_to_the_same_bits() {
    let ball = ball();
    let faces = face_ids(&ball);
    let size = [512, 512];
    let first = unfolded(&ball, &faces, size, None, 40., &[]);
    let again = unfolded(&ball, &faces, size, None, 40., &[]);
    assert_eq!(first, again);
    assert_eq!(uv_bits(&first.layout.mesh), uv_bits(&again.layout.mesh));
    // The faces are taken in the order of the piece, whatever the order they are named in.
    let mut shuffled = faces.clone();
    shuffled.reverse();
    shuffled.rotate_left(100);
    let named = unfolded(&ball, &shuffled, size, None, 40., &[]);
    assert_eq!(uv_bits(&named.layout.mesh), uv_bits(&first.layout.mesh));
    // A ball is curved two ways and does not lie flat without cuts: its faces open in
    // branches around the cuts, none on another (`unfolded` checks the pixels).
    assert!(first.islands < faces.len() / 8, "{}", first.islands);
    let open = unfolded(&ball, &faces, size, None, 180., &[]);
    // Checked on the pixels of a large image too, where the faces are many pixels wide.
    let large = [4096, 4096];
    for unfolded in [&first, &open] {
        let wide = uv::unfold_layout(
            &ball,
            &faces,
            large,
            Some(unfolded.layout.density * 8.),
            if unfolded == &first { 40. } else { 180. },
            &[],
        )
        .unwrap();
        assert_eq!(
            uv::overlaps_within_islands(&wide.layout.mesh, large).unwrap(),
            []
        );
    }
    println!(
        "ball of {} faces: {} islands at 40° ({} px per unit), {} at 180°",
        faces.len(),
        first.islands,
        first.layout.density,
        open.islands
    );
}

#[test]
fn within_a_density_that_fits_the_bits_are_those_of_that_density() {
    let size = [256, 256];
    let mut prism = prism();
    for angle in [0., 36., 90.] {
        for most in [7.3, 20., 41.7] {
            let faces = face_ids(&prism);
            let exact = unfolded(&prism, &faces, size, Some(most), angle, &[]);
            let within = uv::unfold_layout_within(&prism, &faces, size, most, angle, &[]).unwrap();
            assert_eq!(within, exact, "{most} at {angle}");
            assert_eq!(within.layout.wanted, Some(within.layout.density));
        }
    }
    // Some of the faces, with the others at another size: theirs is not looked at.
    prism = uv::unfold_layout(&prism, &face_ids(&prism), size, Some(30.), 36., &[])
        .unwrap()
        .layout
        .mesh;
    let some: Vec<ComponentId> = face_ids(&prism).into_iter().take(5).collect();
    let exact = unfolded(&prism, &some, size, Some(12.), 36., &[]);
    let within = uv::unfold_layout_within(&prism, &some, size, 12., 36., &[]).unwrap();
    assert_eq!(within, exact);
}

#[test]
fn faces_on_whole_pixels_measured_again_stay_on_them() {
    // Six faces of 64 pixels, whose measured density may come out a hair above 64.
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    let size = [256, 256];
    let laid = unfolded(&cube, &faces, size, Some(64.), 36., &[])
        .layout
        .mesh;
    let above = f32::from_bits(64f32.to_bits() + 1);
    let asked = unfolded(&laid, &faces, size, Some(above), 36., &[]);
    assert!(
        !uv::same_places(&laid, &asked.layout.mesh),
        "65 pixels each"
    );
    for most in [uv::texel_density(&laid, &faces, size).unwrap(), 64., above] {
        let again = uv::unfold_layout_within(&laid, &faces, size, most, 36., &[]).unwrap();
        assert_eq!(uv_bits(&again.layout.mesh), uv_bits(&laid), "{most}");
        assert_eq!(again.layout.wanted, Some(again.layout.density));
    }
}

#[test]
fn within_a_density_that_does_not_fit_the_largest_below_it_is_taken() {
    let prism = prism();
    let cube = shape(Primitive::Cube);
    let ball = ball();
    let (walls_piece, walls) = extruded();
    let half: Vec<ComponentId> = face_ids(&ball).into_iter().step_by(2).collect();
    // The last ones leave faces out, whose room is taken and whose size is not looked at.
    for (what, mesh, faces, size) in [
        ("prism", &prism, face_ids(&prism), [256, 128]),
        ("cube", &cube, face_ids(&cube), [256, 256]),
        ("ball", &ball, face_ids(&ball), [128, 128]),
        ("walls", &walls_piece, walls, [256, 256]),
        ("half a ball", &ball, half, [256, 256]),
    ] {
        let fits =
            |density: f32| uv::unfold_layout(mesh, &faces, size, Some(density), 36., &[]).is_ok();
        let rest: Vec<ComponentId> = face_ids(mesh)
            .into_iter()
            .filter(|face| !faces.contains(face))
            .collect();
        let free = uv::unfold_layout(mesh, &faces, size, None, 36., &[]).unwrap();
        for most in [2000., free.layout.density * 2.5] {
            assert!(!fits(most), "{what}");
            let found = uv::unfold_layout_within(mesh, &faces, size, most, 36., &[]).unwrap();
            let density = found.layout.density;
            assert_eq!(found.layout.wanted, Some(most), "{what}");
            assert!(
                density < most && fits(density * 0.999_999),
                "{what}: {density}"
            );
            assert!(!fits(density * 1.0006), "{what}: more than {density} fits");
            // As large as what the tries of a tenth less find, or larger.
            if rest.is_empty() {
                assert!(density >= free.layout.density * 0.999, "{what}: {density}");
            }
            assert_eq!(uv::overlapping_faces(&found.layout.mesh, size).unwrap(), []);
            assert_eq!(
                uv::islands_among(&found.layout.mesh, &faces).len(),
                found.islands,
                "{what}"
            );
            let left = |mesh: &EditableMesh| -> Vec<_> {
                rest.iter().map(|face| mesh.face(*face).cloned()).collect()
            };
            assert!(left(&found.layout.mesh) == left(mesh), "{what}");
        }
    }
}

/// Unfolds `faces` again at the size they measure, as the editor does on each click.
fn again(mesh: &EditableMesh, size: [u32; 2], angle: f64) -> uv::Unfolded {
    let faces = face_ids(mesh);
    let today = uv::laid_density(mesh, &faces, size).unwrap();
    uv::unfold_layout_within(mesh, &faces, size, today, angle, &[]).unwrap()
}

/// `count` flat rectangles apart from one another, of sides from 0.3 to 2.3 drawn from `seed`.
fn plates(count: usize, seed: u64) -> EditableMesh {
    let mut state = seed;
    let mut side = || {
        // SplitMix64.
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        0.3 + ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32 * 2.
    };
    let mut data = MeshData::default();
    for plate in 0..count {
        let (wide, tall, x) = (side(), side(), plate as f32 * 3.);
        let corners = [[0., 0.], [0., tall], [wide, tall], [wide, 0.]]
            .map(|[across, up]| Corner {
                vertex: data.add_vertex(Vec3::new(x + across, up, 0.)).unwrap(),
                uv: [0., 0.],
                normal: None,
            })
            .to_vec();
        data.add_face(corners).unwrap();
    }
    data.complete_edges().unwrap();
    EditableMesh::new(data).unwrap()
}

/// Plates drawn from as many `seeds` for each count and image, unfolded at a size that fits and
/// at one that does not, stay where they are when unfolded again: the largest size that fits may
/// end an island right past a whole pixel.
fn assert_plates_stay(seeds: [u64; 4]) {
    let cases = [(30, 512), (90, 512), (240, 256), (240, 1024)];
    for ((count, side), seeds) in cases.into_iter().zip(seeds) {
        let size = [side, side];
        for seed in 0..seeds {
            let mesh = plates(count, seed);
            let faces = face_ids(&mesh);
            let room = f64::from(side) / (count as f64).sqrt();
            for most in [room as f32 * 0.31, room as f32 * 4.] {
                let mut laid = uv::unfold_layout_within(&mesh, &faces, size, most, 36., &[])
                    .unwrap()
                    .layout;
                assert!(laid.density <= most);
                // Not a tenth of a percent is given up for it where the size fits.
                assert!(laid.wanted == Some(most) || laid.density > most * 0.999);
                for click in 0..3 {
                    let next = again(&laid.mesh, size, 36.).layout;
                    let what = format!("{count} on {side}, {seed}, {most}: click {click}");
                    assert!(uv::same_places(&laid.mesh, &next.mesh), "{what}");
                    assert_eq!(next.wanted, Some(next.density), "{what}");
                    laid = next;
                }
            }
        }
    }
}

#[test]
fn faces_unfolded_again_at_the_size_they_measure_stay_where_they_are() {
    assert_plates_stay([8, 6, 2, 2]);
    // A ball on the largest image.
    let ball = primitives::generate(Primitive::Sphere, 16, Parameters::default()).unwrap();
    let first = again(&ball, [8192, 8192], 20.).layout.mesh;
    assert!(uv::same_places(
        &first,
        &again(&first, [8192, 8192], 20.).layout.mesh
    ));
}

#[test]
#[ignore = "heavy: the portable workflow runs it in release"]
fn heavy_faces_unfolded_again_stay_where_they_are_for_many_pieces() {
    assert_plates_stay([40, 30, 10, 6]);
}

/// A floor of 6 by 6 squares with its vertices up or down by as much as `bump`: most faces are
/// folded.
fn bumpy(bump: f32) -> EditableMesh {
    let mut data = MeshData::default();
    let vertices: Vec<ComponentId> = (0..49)
        .map(|at| {
            let (x, z) = (at % 7, at / 7);
            let up = [0., 1., -1., 0., 1., 0., -1.][(x * 3 + z * z * 2 + x * z) % 7] * bump;
            data.add_vertex(Vec3::new(x as f32, up, z as f32)).unwrap()
        })
        .collect();
    for at in 0..36 {
        let first = at / 6 * 7 + at % 6;
        let corners = [first, first + 7, first + 8, first + 1].map(|vertex| Corner {
            vertex: vertices[vertex],
            uv: [0., 0.],
            normal: None,
        });
        data.add_face(corners.to_vec()).unwrap();
    }
    data.complete_edges().unwrap();
    EditableMesh::new(data).unwrap()
}

#[test]
fn folded_faces_measure_the_size_they_were_laid_out_at() {
    let size = [512, 512];
    for bump in [0., 0.1, 0.3, 0.6] {
        let mesh = bumpy(bump);
        let faces = face_ids(&mesh);
        let folded = mesh.prepared().folded.len();
        assert_eq!(folded > 18, bump > 0., "{folded} at {bump}");
        let laid = unfolded(&mesh, &faces, size, Some(40.), 36., &[])
            .layout
            .mesh;
        for (_, density) in uv::laid_densities(&laid, &faces, size) {
            assert!((density - 40.).abs() < 1e-2, "{density} at {bump}");
        }
        // Over the area of the bent face the size reads smaller, each time a little more.
        let real = uv::texel_density(&laid, &faces, size).unwrap();
        assert_eq!(real < 39.95, bump > 0.1, "{real} at {bump}");
        let next = again(&laid, size, 36.).layout;
        assert!(uv::same_places(&laid, &next.mesh), "at {bump}");
    }
}

#[test]
fn a_stretch_is_told_by_direction_and_not_by_area() {
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    let size = [512, 256];
    let one = uv::UvSelection::from_faces(&cube, &faces[..1]);
    let told = |after: &EditableMesh| {
        let found = uv::stretches(&cube, after, &faces, size);
        assert_eq!(found.len(), 6);
        for (_, [least, most]) in &found[1..] {
            assert!((least - 1.).abs() < 1e-5 && (most - 1.).abs() < 1e-5);
        }
        found[0].1
    };
    let near = |found: [f64; 2], expected: [f64; 2]| {
        let off = DVec2::from(found) - DVec2::from(expected);
        assert!(off.abs().max_element() < 1e-4, "{found:?} {expected:?}");
    };
    near(told(&cube), [1., 1.]);
    // Moved, turned and mirrored, the picture is the same.
    let half = uv::scale(&cube, &one, Vec2::splat(0.5), None, size).unwrap();
    near(told(&half), [0.5, 0.5]);
    let smaller = uv::UvSelection::from_faces(&half, &faces[..1]);
    let turned = uv::rotate(&half, &smaller, 0.5, None, size).unwrap();
    near(told(&turned), [0.5, 0.5]);
    let mirrored = uv::mirror(&turned, &smaller, uv::Flip::Horizontal, None, size).unwrap();
    near(told(&mirrored), [0.5, 0.5]);
    // Narrower in one direction, whichever it is.
    let thin = uv::scale(&cube, &one, Vec2::new(0.5, 1.), None, size).unwrap();
    near(told(&thin), [0.5, 1.]);
    // A face with no size on the image had no picture to stretch.
    let flat = plates(2, 1);
    assert_eq!(uv::stretches(&flat, &flat, &face_ids(&flat), size), []);
}

#[test]
fn within_a_density_only_what_fits_at_none_is_refused() {
    let ball = ball();
    let faces = face_ids(&ball);
    let refused = uv::unfold_layout_within(&ball, &faces, [8, 8], 50., 0., &[]).unwrap_err();
    assert_eq!(
        refused,
        uv::unfold_layout(&ball, &faces, [8, 8], None, 0., &[]).unwrap_err()
    );
    assert!(refused.contains("nem reduzidas"), "{refused}");
    for most in [0., -3., f32::NAN, f32::INFINITY] {
        let refused = uv::unfold_layout_within(&ball, &faces, [64, 64], most, 36., &[]);
        assert!(refused.unwrap_err().contains("densidade"), "{most}");
    }
}

#[test]
fn the_islands_of_some_faces_and_their_sizes_do_not_look_at_the_rest() {
    // A row of four faces, joined on the image.
    let row = primitives::generate(
        Primitive::Plane,
        8,
        Parameters {
            plane_divisions: [4, 1],
            ..Default::default()
        },
    )
    .unwrap();
    let ids = face_ids(&row);
    assert_eq!(uv::islands_among(&row, &ids), std::slice::from_ref(&ids));
    // The first and the last two: what joined them is not one of them.
    let some = [ids[3], ids[0], ids[2], 9999];
    assert_eq!(
        uv::islands_among(&row, &some),
        [vec![ids[0]], vec![ids[2], ids[3]]]
    );
    assert!(uv::islands_among(&row, &[]).is_empty());
    // One size for each face, in the order of the piece, and their median.
    let size = [64, 64];
    let grown = uv::scale(
        &row,
        &uv::UvSelection::from_faces(&row, &ids[..1]),
        Vec2::splat(0.5),
        None,
        size,
    )
    .unwrap();
    let sizes = uv::texel_densities(&grown, &some, size);
    let found: Vec<ComponentId> = sizes.iter().map(|(face, _)| *face).collect();
    assert_eq!(found, [ids[0], ids[2], ids[3]]);
    assert!((sizes[1].1 / sizes[0].1 - 2.).abs() < 1e-4, "{sizes:?}");
    assert_eq!(
        uv::texel_density(&grown, &some, size),
        Some(sizes[1].1 as f32)
    );
    assert!(!uv::same_places(&row, &grown) && uv::same_places(&row, &row.clone()));
}

#[test]
fn refusals_name_the_angle_and_the_seams() {
    let cube = shape(Primitive::Cube);
    let faces = face_ids(&cube);
    for angle in [-1., 180.5, f64::NAN, f64::INFINITY] {
        let error = uv::unfold_layout(&cube, &faces, [64, 64], None, angle, &[]).unwrap_err();
        assert!(error.contains("ângulo"), "{error}");
    }
    let error = uv::unfold_layout(&cube, &faces, [64, 64], None, 40., &[99_999]).unwrap_err();
    assert!(error.contains("costura"), "{error}");
    let error = uv::unfold_layout(&cube, &faces, [64, 64], Some(0.), 40., &[]).unwrap_err();
    assert!(error.contains("densidade"), "{error}");
    let error = uv::unfold_layout(&cube, &[], [64, 64], None, 40., &[]).unwrap_err();
    assert!(error.contains("Selecione as faces"), "{error}");
    // Too large for the image: the refusal of the automatic layout, for one island.
    let error = uv::unfold_layout(&cube, &faces, [64, 64], Some(100.), 90., &[]).unwrap_err();
    assert!(error.contains("a ilha pede"), "{error}");
}

/// A tube of `around` walls by `rows`, without UVs: a ring of quads around the Y axis.
fn tube(around: usize, rows: usize) -> EditableMesh {
    let mut data = MeshData::default();
    let mut ids = Vec::with_capacity(around * (rows + 1));
    for row in 0..=rows {
        for step in 0..around {
            let turn = step as f32 / around as f32 * std::f32::consts::TAU;
            let at = Vec3::new(10. * turn.cos(), row as f32 * 0.1, 10. * turn.sin());
            ids.push(data.add_vertex(at).unwrap());
        }
    }
    let corner = |vertex| Corner {
        vertex,
        uv: [0., 0.],
        normal: None,
    };
    let at = |row: usize, step: usize| ids[row * around + step];
    for row in 0..rows {
        for step in 0..around {
            let next = (step + 1) % around;
            data.add_face(vec![
                corner(at(row, step)),
                corner(at(row + 1, step)),
                corner(at(row + 1, next)),
                corner(at(row, next)),
            ])
            .unwrap();
        }
    }
    data.complete_edges().unwrap();
    EditableMesh::new(data).unwrap()
}

/// A tube of 400 walls by `rows` opens along one line within `limit`.
fn assert_tube_unfolds_within(rows: usize, limit: Duration) {
    let large = tube(400, rows);
    let faces = face_ids(&large);
    assert_eq!(faces.len(), 400 * rows);
    let size = [2048, 2048];
    let started = Instant::now();
    let result = uv::unfold_layout(&large, &faces, size, None, 40., &[]).unwrap();
    let took = started.elapsed();
    let started = Instant::now();
    let auto = uv::auto_layout(&large, &faces, size, None).unwrap();
    println!(
        "{} faces: unfold {took:?}, automatic layout {:?}",
        faces.len(),
        started.elapsed()
    );
    assert_eq!(result.islands, 1);
    assert_eq!(uv::seams(&result.layout.mesh, &faces).len(), rows);
    assert!(auto.density > 0.);
    assert!(took < limit, "{took:?}");
}

#[test]
fn a_large_piece_unfolds_within_seconds() {
    // 50,000 faces.
    assert_tube_unfolds_within(125, Duration::from_secs(5));
}

#[test]
#[ignore = "heavy: the portable workflow runs it in release"]
fn heavy_the_largest_piece_unfolds_within_seconds() {
    // 200,000 faces, the most a piece may have.
    assert_tube_unfolds_within(500, Duration::from_secs(20));
    let size = [2048, 2048];
    // A ball of 65,536 faces, curved two ways: many faces kept out of islands by the overlap
    // test before they find their place.
    let ball = primitives::generate(
        Primitive::Sphere,
        256,
        Parameters {
            latitude: 256,
            ..Default::default()
        },
    )
    .unwrap();
    let faces = face_ids(&ball);
    for angle in [40., 180.] {
        let started = Instant::now();
        let result = uv::unfold_layout(&ball, &faces, size, None, angle, &[]).unwrap();
        let took = started.elapsed();
        println!(
            "{} faces of a ball at {angle}°: {} islands in {took:?}",
            faces.len(),
            result.islands
        );
        assert!(took < Duration::from_secs(20), "{took:?}");
    }
}
