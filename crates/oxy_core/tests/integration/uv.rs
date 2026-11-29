//! The core of the UV editor: islands, what can be selected on the image, the edits made in
//! pixels, the layouts from the view and by size, the overlaps, and the painting that goes along.
use glam::{DAffine2, Mat4, Vec2, Vec3};
use oxy_core::{
    document::Primitive,
    geometry::{
        ComponentId, EditableMesh, atlas, operations,
        primitives::{self, Parameters},
        selection::{Mode, Selection},
        uv::{self, Flip, UvCorner, UvRect, UvSelection},
    },
    painting::{
        PaintImage,
        mask::{face_mask, face_runs},
        uv_move::move_pixels,
    },
};
use std::f32::consts::FRAC_PI_2;

const CLEAR: [u8; 4] = [0; 4];
/// How the refusal of an automatic layout without room starts; the rest tells the sizes.
const NO_ROOM: &str = "Não há espaço livre na textura para essas faces";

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

/// A flat piece of `columns` by `rows` square faces whose UVs go from `min` to `max`.
fn sheet(columns: u32, rows: u32, min: [f32; 2], max: [f32; 2]) -> EditableMesh {
    let plane = primitives::generate(
        Primitive::Plane,
        8,
        Parameters {
            plane_divisions: [columns, rows],
            ..Default::default()
        },
    )
    .unwrap();
    let mut data = plane.data().clone();
    for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
        for axis in 0..2 {
            corner.uv[axis] = min[axis] + corner.uv[axis] * (max[axis] - min[axis]);
        }
    }
    EditableMesh::new(data).unwrap()
}

/// One square face whose UVs go from `min` to `max`.
fn quad(min: [f32; 2], max: [f32; 2]) -> EditableMesh {
    sheet(1, 1, min, max)
}

/// A cube whose top was pulled up: the cube keeps its atlas, on the top-left quarter of an
/// image twice as large, and the four new walls sit in cells of their own. The piece, the
/// walls and the size of the image.
fn extruded() -> (EditableMesh, Vec<ComponentId>, [u32; 2]) {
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
    assert_eq!(placed.expansion, 2);
    assert_eq!(pulled.new_faces.len(), 4);
    (placed.mesh, pulled.new_faces, [512, 512])
}

/// Every pixel differs, some translucent or empty.
fn busy(width: u32, height: u32) -> PaintImage {
    let mut image = PaintImage::new(width, height, CLEAR).unwrap();
    for y in 0..height {
        for x in 0..width {
            let alpha = match (x + y) % 5 {
                0 => 0,
                1 => 90,
                _ => 255,
            };
            image.set_pixel(x, y, [(x * 5) as u8, (y * 6) as u8, (x + y) as u8, alpha]);
        }
    }
    image
}

/// The corners of a face on an image of `size`, in pixels.
fn corners(mesh: &EditableMesh, face: ComponentId, size: [u32; 2]) -> Vec<Vec2> {
    mesh.face(face)
        .unwrap()
        .corners
        .iter()
        .map(|corner| Vec2::from(corner.uv) * Vec2::new(size[0] as f32, size[1] as f32))
        .collect()
}

/// The rectangle around a face on an image of `size`, in pixels: its corner and its sides.
fn rect(mesh: &EditableMesh, face: ComponentId, size: [u32; 2]) -> (Vec2, Vec2) {
    let corners = corners(mesh, face, size);
    let min = corners.iter().copied().fold(Vec2::INFINITY, Vec2::min);
    let max = corners.iter().copied().fold(Vec2::NEG_INFINITY, Vec2::max);
    (min, max - min)
}

/// The length of each side of a face on an image of `size`, in pixels.
fn sides(mesh: &EditableMesh, face: ComponentId, size: [u32; 2]) -> Vec<f32> {
    let corners = corners(mesh, face, size);
    (0..corners.len())
        .map(|i| corners[i].distance(corners[(i + 1) % corners.len()]))
        .collect()
}

fn all(mesh: &EditableMesh) -> UvSelection {
    UvSelection::from_faces(mesh, &face_ids(mesh))
}

#[track_caller]
fn near(a: Vec2, b: Vec2, tolerance: f32) {
    assert!(a.abs_diff_eq(b, tolerance), "{a} is not {b}");
}

/// The same UVs on every corner, within `tolerance`.
#[track_caller]
fn same_uvs(a: &EditableMesh, b: &EditableMesh, tolerance: f32) {
    for (one, other) in a.data().faces.iter().zip(&b.data().faces) {
        for (x, y) in one.corners.iter().zip(&other.corners) {
            near(Vec2::from(x.uv), Vec2::from(y.uv), tolerance);
        }
    }
}

/// An edit of UVs leaves the piece valid and changes nothing but UVs.
#[track_caller]
fn only_uvs_changed(before: &EditableMesh, after: &EditableMesh) {
    EditableMesh::new(after.data().clone()).expect("the edited piece is a valid mesh");
    let (old, new) = (before.data(), after.data());
    assert_eq!(old.vertices, new.vertices);
    assert_eq!(old.edges, new.edges);
    assert_eq!((old.next_id, old.shading), (new.next_id, new.shading));
    assert_eq!(old.faces.len(), new.faces.len());
    for (a, b) in old.faces.iter().zip(&new.faces) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.corners.len(), b.corners.len());
        for (x, y) in a.corners.iter().zip(&b.corners) {
            assert_eq!((x.vertex, x.normal), (y.vertex, y.normal));
            assert!(Vec2::from(y.uv).is_finite());
        }
    }
}

#[test]
fn the_atlas_of_a_cube_is_a_strip_of_three_faces_and_three_faces_alone() {
    let cube = shape(Primitive::Cube);
    let f = face_ids(&cube);
    let islands = uv::islands(&cube);
    let faces: Vec<_> = islands.iter().map(|island| island.faces.clone()).collect();
    // The first row of the atlas runs around the cube: front, right and back share their edges
    // on the image too. The second row only puts the faces side by side.
    assert_eq!(
        faces,
        [vec![f[0], f[1], f[2]], vec![f[3]], vec![f[4]], vec![f[5]]]
    );
    near(islands[0].bounds.min, Vec2::ZERO, 1e-6);
    near(islands[0].bounds.max, Vec2::new(1., 0.5), 1e-6);
    near(islands[2].bounds.min, Vec2::new(1. / 3., 0.5), 1e-6);
    near(islands[2].bounds.max, Vec2::new(2. / 3., 1.), 1e-6);
    assert_eq!(uv::islands(&cube), islands);
    assert_eq!(uv::island_of(&cube, f[2]), Some(islands[0].clone()));
    assert_eq!(uv::island_of(&cube, f[5]), Some(islands[3].clone()));
    assert_eq!(uv::island_of(&cube, 9999), None);

    // Each wall of the pulled top is alone in its cell; the cube under it is as it was.
    let (piece, walls, _) = extruded();
    let islands = uv::islands(&piece);
    assert_eq!(islands.len(), 8);
    for wall in &walls {
        assert_eq!(uv::island_of(&piece, *wall).unwrap().faces, [*wall]);
    }
    assert_eq!(islands[0].faces, [f[0], f[1], f[2]]);
}

#[test]
fn a_seam_keeps_its_two_sides_as_different_points() {
    let cylinder = shape(Primitive::Cylinder);
    let f = face_ids(&cylinder);
    // The eight sides are one island that the seam opens, and each cap is another.
    let islands = uv::islands(&cylinder);
    assert_eq!(islands.len(), 3);
    assert_eq!(islands[0].faces, f[..8]);
    near(islands[0].bounds.max, Vec2::new(1., 0.5), 1e-6);

    // The first side starts at the seam and the last one ends there, on the same vertices.
    let first = cylinder.face(f[0]).unwrap();
    let last = cylinder.face(f[7]).unwrap();
    assert_eq!(first.corners[1].vertex, last.corners[0].vertex);
    let left = uv::point_of(
        &cylinder,
        UvCorner {
            face: f[0],
            corner: 1,
        },
    )
    .unwrap();
    let right = uv::point_of(
        &cylinder,
        UvCorner {
            face: f[7],
            corner: 0,
        },
    )
    .unwrap();
    assert_eq!(left.vertex, right.vertex);
    assert_eq!(left.corners.len(), 1);
    assert_eq!(right.corners.len(), 1);
    near(left.uv, Vec2::new(0., 0.), 1e-6);
    near(right.uv, Vec2::new(1., 0.), 1e-6);
    // Away from the seam, two sides meet in one point.
    let joined = uv::point_of(
        &cylinder,
        UvCorner {
            face: f[0],
            corner: 0,
        },
    )
    .unwrap();
    assert_eq!(
        joined.corners,
        [
            UvCorner {
                face: f[0],
                corner: 0
            },
            UvCorner {
                face: f[1],
                corner: 1
            }
        ]
    );
    // Every corner is in one point, and only one.
    let points = uv::points(&cylinder);
    let total: usize = cylinder.data().faces.iter().map(|f| f.corners.len()).sum();
    assert_eq!(points.iter().map(|p| p.corners.len()).sum::<usize>(), total);
    assert_eq!(UvSelection::from_points(&points).corners.len(), total);

    // Moving the point of one side of the seam leaves the other side where it is.
    let moved = uv::translate(
        &cylinder,
        &UvSelection::from_points(&[left]),
        Vec2::new(0.05, 0.05),
        [64, 64],
    )
    .unwrap();
    only_uvs_changed(&cylinder, &moved);
    assert_eq!(uv::changed_faces(&cylinder, &moved), [f[0]]);
    near(
        Vec2::from(moved.face(f[0]).unwrap().corners[1].uv),
        Vec2::new(0.05, 0.05),
        1e-6,
    );
    // A joined point takes both of its faces along, and they stay joined.
    let moved = uv::translate(
        &cylinder,
        &UvSelection::from_points(&[joined]),
        Vec2::new(0., 0.05),
        [64, 64],
    )
    .unwrap();
    assert_eq!(uv::changed_faces(&cylinder, &moved), [f[0], f[1]]);
    assert_eq!(uv::islands(&moved).len(), 3);
}

#[test]
fn points_and_faces_are_picked_on_the_image() {
    let cylinder = shape(Primitive::Cylinder);
    let size = [512, 256];
    // The point between the first two sides is at an eighth of the width, on the top row.
    let at = Vec2::new(0.125, 0.);
    let picked = uv::pick_point(&cylinder, at + Vec2::new(3. / 512., 0.), 4., size).unwrap();
    near(picked.uv, at, 1e-6);
    assert_eq!(picked.corners.len(), 2);
    // The reach is in pixels: five of them are too far across and down, on an image where
    // five pixels down are twice as much UV as five across.
    assert!(uv::pick_point(&cylinder, at + Vec2::new(5. / 512., 0.), 4., size).is_none());
    assert!(uv::pick_point(&cylinder, at + Vec2::new(0., 5. / 256.), 4., size).is_none());
    assert!(uv::pick_point(&cylinder, at + Vec2::new(0., 3. / 256.), 4., size).is_some());
    assert!(uv::pick_point(&cylinder, at, 4., [0, 0]).is_none());
    // Between two points, the nearest.
    let nearer = uv::pick_point(&cylinder, Vec2::new(0.2, 0.), 64., size).unwrap();
    near(nearer.uv, Vec2::new(0.25, 0.), 1e-6);

    let cube = shape(Primitive::Cube);
    let c = face_ids(&cube);
    let inside = UvRect::new(Vec2::new(0.25, 0.4), Vec2::new(0.05, 0.1));
    assert_eq!(uv::faces_in_rect(&cube, inside), [c[0]]);
    let across = UvRect::new(Vec2::new(0.25, 0.1), Vec2::new(0.4, 0.4));
    assert_eq!(uv::faces_in_rect(&cube, across), [c[0], c[1]]);
    assert_eq!(uv::faces_in_rect(&cube, UvRect::IMAGE), c);
    let outside = UvRect::new(Vec2::new(1.5, 1.5), Vec2::new(2., 2.));
    assert!(uv::faces_in_rect(&cube, outside).is_empty());
    // Three points sit where the first row meets the second, a third of the way across: the
    // one the front and the right faces share, and one of each face below.
    let spot = UvRect::new(Vec2::new(0.3, 0.45), Vec2::new(0.36, 0.55));
    let points = uv::points_in_rect(&cube, spot);
    assert_eq!(points.len(), 3);
    assert_eq!(
        points.iter().map(|p| p.corners.len()).collect::<Vec<_>>(),
        [2, 1, 1]
    );
    assert!(uv::points_in_rect(&cube, outside).is_empty());
}

#[test]
fn a_selection_is_made_of_islands_faces_or_points() {
    let cube = shape(Primitive::Cube);
    let f = face_ids(&cube);
    let face = UvSelection::from_faces(&cube, &[f[1], f[1], 9999]);
    assert_eq!(face.corners.len(), 4);
    assert_eq!(face.faces(&cube), [f[1]]);
    let bounds = uv::bounds(&cube, &face).unwrap();
    near(bounds.min, Vec2::new(1. / 3., 0.), 1e-6);
    near(bounds.max, Vec2::new(2. / 3., 0.5), 1e-6);
    // With the corners that sit on its points, the face takes the edges of its neighbours.
    let joined = face.joined(&cube);
    assert_eq!(joined.corners.len(), 8);
    assert_eq!(joined.faces(&cube), [f[0], f[1], f[2]]);
    let island = UvSelection::from_islands(&cube, &[f[1]]);
    assert_eq!(island.corners.len(), 12);
    assert_eq!(island, UvSelection::from_faces(&cube, &f[..3]));
    assert_eq!(
        UvSelection::from_islands(&cube, &[f[4]]).faces(&cube),
        [f[4]]
    );
    assert!(UvSelection::from_faces(&cube, &[9999]).is_empty());
    assert_eq!(uv::bounds(&cube, &UvSelection::default()), None);

    // A selection that does not serve the piece is refused with a reason.
    let size = [96, 64];
    let error = uv::translate(&cube, &UvSelection::default(), Vec2::ZERO, size).unwrap_err();
    assert!(
        error.contains("Selecione ilhas, faces ou pontos"),
        "{error}"
    );
    let stale = UvSelection {
        corners: vec![UvCorner {
            face: f[0],
            corner: 4,
        }],
    };
    for error in [
        uv::translate(&cube, &stale, Vec2::ZERO, size).unwrap_err(),
        uv::rotate_quarter(&cube, &stale, 1, size).unwrap_err(),
        uv::snap_to_pixels(&cube, &stale, size).unwrap_err(),
    ] {
        assert!(error.contains("não existe mais nesta peça"), "{error}");
    }
    assert_eq!(uv::bounds(&cube, &stale), None);
    let error = uv::translate(&cube, &face, Vec2::ZERO, [0, 64]).unwrap_err();
    assert!(error.contains("não tem pixels"), "{error}");
}

#[test]
fn a_turn_on_an_image_that_is_not_square_keeps_the_shape_in_pixels() {
    let size = [512, 256];
    // 128 by 64 pixels.
    let piece = quad([0.25, 0.25], [0.5, 0.5]);
    let face = face_ids(&piece)[0];
    let selection = all(&piece);
    let before = sides(&piece, face, size);
    let turned = uv::rotate(&piece, &selection, 0.5, None, size).unwrap();
    only_uvs_changed(&piece, &turned);
    let after = sides(&turned, face, size);
    for (a, b) in before.iter().zip(&after) {
        assert!((a - b).abs() < 1e-3, "{a} {b}");
    }
    // Still a rectangle in pixels, around the same centre, and no longer one in UV.
    let at = corners(&turned, face, size);
    for i in 0..4 {
        let (a, b, c) = (at[i], at[(i + 1) % 4], at[(i + 2) % 4]);
        assert!((b - a).dot(c - b).abs() < 1e-2);
    }
    near(at.iter().sum::<Vec2>() / 4., Vec2::new(192., 96.), 1e-3);
    let in_uv: Vec<Vec2> = at.iter().map(|p| *p / Vec2::new(512., 256.)).collect();
    assert!((in_uv[1] - in_uv[0]).dot(in_uv[2] - in_uv[1]).abs() > 1e-3);
    // Clockwise as seen on the image: the top side now goes down to the right.
    let top = at
        .iter()
        .zip(corners(&piece, face, size))
        .filter(|(_, old)| old.y < 65.)
        .map(|(new, _)| *new)
        .collect::<Vec<_>>();
    let (left, right) = if top[0].x < top[1].x {
        (top[0], top[1])
    } else {
        (top[1], top[0])
    };
    assert!(right.y > left.y + 10.);

    // A quarter turn by the angle, four times, comes back to the start.
    let mut around = piece.clone();
    for _ in 0..4 {
        around = uv::rotate(&around, &selection, FRAC_PI_2, None, size).unwrap();
    }
    same_uvs(&around, &piece, 1e-5);
    // A pivot of one's own: half a turn around the centre of the image.
    let across = uv::rotate(
        &piece,
        &selection,
        std::f32::consts::PI,
        Some(Vec2::splat(0.5)),
        size,
    )
    .unwrap();
    let (corner, extent) = rect(&across, face, size);
    near(corner, Vec2::new(256., 128.), 1e-3);
    near(extent, Vec2::new(128., 64.), 1e-3);
}

#[test]
fn four_quarter_turns_give_back_the_original() {
    let size = [512, 256];
    let piece = quad([0.25, 0.25], [0.5, 0.5]);
    let face = face_ids(&piece)[0];
    let selection = all(&piece);
    let once = uv::rotate_quarter(&piece, &selection, 1, size).unwrap();
    only_uvs_changed(&piece, &once);
    // 128 by 64 pixels became 64 by 128 around the same centre.
    let (corner, extent) = rect(&once, face, size);
    near(corner, Vec2::new(160., 32.), 1e-4);
    near(extent, Vec2::new(64., 128.), 1e-4);
    // Clockwise: the corner that was at the top-left is now at the top-right.
    let old = corners(&piece, face, size);
    let new = corners(&once, face, size);
    let first = old
        .iter()
        .position(|p| p.abs_diff_eq(Vec2::new(128., 64.), 1e-3))
        .unwrap();
    near(new[first], Vec2::new(224., 32.), 1e-4);
    let mut turned = piece.clone();
    for _ in 0..4 {
        turned = uv::rotate_quarter(&turned, &selection, 1, size).unwrap();
    }
    same_uvs(&turned, &piece, 1e-6);
    let back = uv::rotate_quarter(&once, &selection, -1, size).unwrap();
    same_uvs(&back, &piece, 1e-6);
    let half = uv::rotate_quarter(&piece, &selection, 2, size).unwrap();
    let twice = uv::rotate_quarter(&once, &selection, 1, size).unwrap();
    same_uvs(&half, &twice, 1e-6);
    same_uvs(
        &uv::rotate_quarter(&piece, &selection, 5, size).unwrap(),
        &once,
        1e-6,
    );
    same_uvs(
        &uv::rotate_quarter(&piece, &selection, 0, size).unwrap(),
        &piece,
        0.,
    );

    // Three pixels by four: the centre is between pixels one way and not the other, and the
    // turn still lands on whole pixels, with the corner of the bounds where it was.
    let size = [16, 16];
    let small = quad([4. / 16., 4. / 16.], [7. / 16., 8. / 16.]);
    let face = face_ids(&small)[0];
    let selection = all(&small);
    let mut turned = small.clone();
    for turn in 0..4 {
        turned = uv::rotate_quarter(&turned, &selection, 1, size).unwrap();
        for corner in corners(&turned, face, size) {
            near(corner, corner.round(), 1e-4);
        }
        let (corner, extent) = rect(&turned, face, size);
        near(corner, Vec2::new(4., 4.), 1e-4);
        let sides = if turn % 2 == 0 { [4., 3.] } else { [3., 4.] };
        near(extent, Vec2::from(sides), 1e-4);
    }
    same_uvs(&turned, &small, 1e-6);

    // The strip of the cube has no room to stand up on its atlas.
    let (piece, _, size) = extruded();
    let strip = UvSelection::from_islands(&piece, &face_ids(&piece)[..1]);
    let error = uv::rotate_quarter(&piece, &strip, 1, size).unwrap_err();
    assert!(error.contains("sairia da imagem"), "{error}");
}

#[test]
fn a_mirror_made_twice_gives_back_the_original() {
    let size = [512, 256];
    let piece = quad([0.25, 0.25], [0.5, 0.5]);
    let face = face_ids(&piece)[0];
    let selection = all(&piece);
    for (flip, axis) in [(Flip::Horizontal, 0), (Flip::Vertical, 1)] {
        let mirrored = uv::mirror(&piece, &selection, flip, None, size).unwrap();
        only_uvs_changed(&piece, &mirrored);
        // The bounds stay; each corner goes to the other side along one axis only.
        assert_eq!(rect(&mirrored, face, size), rect(&piece, face, size));
        let (corner, extent) = rect(&piece, face, size);
        for (old, new) in corners(&piece, face, size)
            .iter()
            .zip(corners(&mirrored, face, size))
        {
            let mut expected = *old;
            expected[axis] = 2. * corner[axis] + extent[axis] - old[axis];
            near(new, expected, 1e-4);
        }
        let back = uv::mirror(&mirrored, &selection, flip, None, size).unwrap();
        same_uvs(&back, &piece, 1e-6);
    }
    // Across the middle of the image, the piece goes to the other half.
    let pivot = Some(Vec2::splat(0.5));
    let other = uv::mirror(&piece, &selection, Flip::Horizontal, pivot, size).unwrap();
    let (corner, extent) = rect(&other, face, size);
    near(corner, Vec2::new(256., 64.), 1e-4);
    near(extent, Vec2::new(128., 64.), 1e-4);
    // The whole atlas of the cube mirrors in place, and its islands hold together.
    let cube = shape(Primitive::Cube);
    let mirrored = uv::mirror(&cube, &all(&cube), Flip::Horizontal, None, [96, 64]).unwrap();
    only_uvs_changed(&cube, &mirrored);
    assert_eq!(uv::islands(&mirrored).len(), 4);
    assert_eq!(uv::changed_faces(&cube, &mirrored), face_ids(&cube));
}

#[test]
fn nothing_leaves_the_image_and_a_drag_stops_at_the_border() {
    let size = [512, 256];
    let piece = quad([0.25, 0.25], [0.5, 0.5]);
    let face = face_ids(&piece)[0];
    let selection = all(&piece);
    for error in [
        uv::translate(&piece, &selection, Vec2::new(0.6, 0.), size).unwrap_err(),
        uv::translate(&piece, &selection, Vec2::new(0., -0.3), size).unwrap_err(),
        uv::scale(&piece, &selection, Vec2::splat(10.), None, size).unwrap_err(),
        uv::rotate(&piece, &selection, 1., Some(Vec2::ZERO), size).unwrap_err(),
        uv::mirror(&piece, &selection, Flip::Horizontal, Some(Vec2::ZERO), size).unwrap_err(),
    ] {
        assert!(error.starts_with("A seleção sairia da imagem."), "{error}");
    }
    // The drag is cut where the bounds reach the border, each axis on its own.
    let delta = uv::clamp_translation(&piece, &selection, Vec2::new(0.6, -0.1));
    assert_eq!(delta, Vec2::new(0.5, -0.1));
    let moved = uv::translate(&piece, &selection, delta, size).unwrap();
    only_uvs_changed(&piece, &moved);
    let (corner, extent) = rect(&moved, face, size);
    near(corner + extent, Vec2::new(512., 102.4), 1e-4);
    assert_eq!(
        uv::clamp_translation(&piece, &selection, Vec2::new(-5., 5.)),
        Vec2::new(-0.25, 0.5)
    );
    assert_eq!(
        uv::clamp_translation(&piece, &selection, Vec2::new(0.1, 0.2)),
        Vec2::new(0.1, 0.2)
    );
    assert_eq!(
        uv::clamp_translation(&piece, &UvSelection::default(), Vec2::ONE),
        Vec2::ZERO
    );
    assert_eq!(
        uv::clamp_translation(&piece, &selection, Vec2::new(f32::NAN, 0.1)),
        Vec2::new(0., 0.1)
    );
    // A piece that is past the border comes back to it; one larger than the image stays.
    let outside = quad([-0.5, 0.25], [-0.25, 0.5]);
    assert_eq!(
        uv::clamp_translation(&outside, &all(&outside), Vec2::ZERO),
        Vec2::new(0.5, 0.)
    );
    let huge = quad([-0.5, 0.25], [1.5, 0.5]);
    assert_eq!(
        uv::clamp_translation(&huge, &all(&huge), Vec2::new(0.3, 0.3)),
        Vec2::new(0., 0.3)
    );

    // A face is never left without area on the image.
    for factors in [Vec2::new(0., 1.), Vec2::new(1., 0.), Vec2::ZERO] {
        let error = uv::scale(&piece, &selection, factors, None, size).unwrap_err();
        assert!(error.contains("sem área na imagem"), "{error}");
    }
    let half = uv::scale(&piece, &selection, Vec2::new(0.5, 2.), None, size).unwrap();
    let (corner, extent) = rect(&half, face, size);
    near(corner, Vec2::new(160., 32.), 1e-4);
    near(extent, Vec2::new(64., 128.), 1e-4);
    // What is not a number is refused, not written into the piece.
    for error in [
        uv::translate(&piece, &selection, Vec2::new(f32::NAN, 0.), size).unwrap_err(),
        uv::rotate(&piece, &selection, f32::INFINITY, None, size).unwrap_err(),
        uv::rotate(&piece, &selection, 1., Some(Vec2::NAN), size).unwrap_err(),
    ] {
        assert!(error.contains("não é"), "{error}");
    }
    // The general form takes any affine change, in pixels.
    let sheared = uv::transform(
        &piece,
        &selection,
        DAffine2::from_cols_array(&[1., 0., 0.5, 1., 0., 0.]),
        size,
    )
    .unwrap();
    only_uvs_changed(&piece, &sheared);
    let at = corners(&sheared, face, size);
    let old = corners(&piece, face, size);
    for (new, old) in at.iter().zip(&old) {
        near(*new, Vec2::new(old.x + 0.5 * old.y, old.y), 1e-3);
    }
}

#[test]
fn points_snap_to_the_corners_of_the_pixels() {
    let size = [16, 16];
    // From (4.16, 4.8) to (8.32, 11.36) pixels.
    let piece = quad([0.26, 0.3], [0.52, 0.71]);
    let face = face_ids(&piece)[0];
    let snapped = uv::snap_to_pixels(&piece, &all(&piece), size).unwrap();
    only_uvs_changed(&piece, &snapped.mesh);
    assert!(snapped.skipped.is_empty());
    let (corner, extent) = rect(&snapped.mesh, face, size);
    assert_eq!((corner, extent), (Vec2::new(4., 5.), Vec2::new(4., 6.)));
    // Already there: nothing moves.
    let again = uv::snap_to_pixels(&snapped.mesh, &all(&piece), size).unwrap();
    assert_eq!(again.mesh, snapped.mesh);
    assert_eq!(
        uv::snap_delta(Vec2::new(0.26, -0.3), size),
        Vec2::new(4. / 16., -5. / 16.)
    );
    assert_eq!(
        uv::snap_delta(Vec2::new(0.26, 0.3), [0, 0]),
        Vec2::new(0.26, 0.3)
    );

    // The atlas of the cube on an image its cells do not divide: every point goes to a whole
    // pixel and the faces that were joined stay joined.
    let cube = shape(Primitive::Cube);
    let size = [100, 100];
    let snapped = uv::snap_to_pixels(&cube, &all(&cube), size).unwrap();
    only_uvs_changed(&cube, &snapped.mesh);
    for face in face_ids(&cube) {
        for corner in corners(&snapped.mesh, face, size) {
            near(corner, corner.round(), 1e-4);
        }
    }
    assert_eq!(uv::islands(&snapped.mesh).len(), 4);
    let (corner, extent) = rect(&snapped.mesh, face_ids(&cube)[1], size);
    near(corner, Vec2::new(33., 0.), 1e-4);
    near(extent, Vec2::new(34., 50.), 1e-4);

    // A face a third of a pixel wide would end as a line: it stays as it is, with the points
    // its neighbour shares, and the neighbour snaps the rest.
    let size = [16, 16];
    let mut data = sheet(2, 1, [0., 0.3], [1., 0.7]).data().clone();
    for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
        corner.uv[0] = match corner.uv[0] {
            u if u < 0.25 => 0.26,
            u if u < 0.75 => 0.28,
            _ => 0.52,
        };
    }
    let pair = EditableMesh::new(data).unwrap();
    let f = face_ids(&pair);
    let snapped = uv::snap_to_pixels(&pair, &all(&pair), size).unwrap();
    only_uvs_changed(&pair, &snapped.mesh);
    assert_eq!(snapped.skipped, [f[0]]);
    assert_eq!(
        corners(&snapped.mesh, f[0], size),
        corners(&pair, f[0], size)
    );
    let mut at = corners(&snapped.mesh, f[1], size);
    at.sort_by(|a, b| (a.x, a.y).partial_cmp(&(b.x, b.y)).unwrap());
    for (corner, expected) in at
        .iter()
        .zip([[4.48, 4.8], [4.48, 11.2], [8., 5.], [8., 11.]])
    {
        near(*corner, Vec2::from(expected), 1e-4);
    }
    assert_eq!(uv::islands(&snapped.mesh).len(), 1);
    // Alone, the thin face has nothing to snap, and says why.
    let error =
        uv::snap_to_pixels(&pair, &UvSelection::from_faces(&pair, &f[..1]), size).unwrap_err();
    assert!(error.contains("mais finas que um pixel"), "{error}");
    // A point past the border goes to the border.
    let outside = quad([-0.2, 0.3], [0.3, 1.2]);
    let snapped = uv::snap_to_pixels(&outside, &all(&outside), size).unwrap();
    let (corner, extent) = rect(&snapped.mesh, face_ids(&outside)[0], size);
    assert_eq!((corner, extent), (Vec2::new(0., 5.), Vec2::new(5., 11.)));
}

#[test]
fn a_projection_lays_the_faces_out_as_the_camera_sees_them() {
    let cube = shape(Primitive::Cube);
    let f = face_ids(&cube);
    let size = [512, 256];
    let front = Mat4::look_at_rh(Vec3::new(0., 0., 5.), Vec3::ZERO, Vec3::Y);
    // The front face is a square: on an image twice as wide as tall it takes the whole height
    // and half the width, in the middle.
    let laid = uv::project_from_view(&cube, &f[..1], front, UvRect::IMAGE, size).unwrap();
    only_uvs_changed(&cube, &laid);
    assert_eq!(uv::changed_faces(&cube, &laid), [f[0]]);
    let (corner, extent) = rect(&laid, f[0], size);
    near(corner, Vec2::new(128., 0.), 1e-3);
    near(extent, Vec2::new(256., 256.), 1e-3);
    // Upright: what is up on the piece is up on the image, and right is right.
    let face = laid.face(f[0]).unwrap();
    for (corner, at) in face.corners.iter().zip(corners(&laid, f[0], size)) {
        let position = laid.position(corner.vertex).unwrap();
        near(
            at,
            Vec2::new(256. + position.x * 256., 128. - position.y * 256.),
            1e-3,
        );
    }
    // The world matrix of the piece comes with the view: twice as large, the same layout.
    let scaled = front * Mat4::from_scale(Vec3::splat(2.));
    let same = uv::project_from_view(&cube, &f[..1], scaled, UvRect::IMAGE, size).unwrap();
    same_uvs(&same, &laid, 1e-6);

    // From the corner, the front and the right faces are seen side by side, each narrower than
    // it is tall, and come out as one island with those proportions inside the target.
    let corner_view = Mat4::look_at_rh(Vec3::new(5., 0., 5.), Vec3::ZERO, Vec3::Y);
    let target = UvRect::new(Vec2::new(0.1, 0.1), Vec2::new(0.9, 0.9));
    let laid = uv::project_from_view(&cube, &f[..2], corner_view, target, size).unwrap();
    only_uvs_changed(&cube, &laid);
    let island = uv::island_of(&laid, f[0]).unwrap();
    assert_eq!(island.faces, [f[0], f[1]]);
    assert_eq!(uv::islands(&laid).len(), 5);
    let wide = 204.8 * 2f32.sqrt();
    let scale = Vec2::new(512., 256.);
    near(
        island.bounds.min * scale,
        Vec2::new(256. - wide / 2., 25.6),
        1e-2,
    );
    near(island.bounds.size() * scale, Vec2::new(wide, 204.8), 1e-2);
    let (_, extent) = rect(&laid, f[0], size);
    near(extent, Vec2::new(wide / 2., 204.8), 1e-2);
    // The front face is to the left of the right one, as on the screen.
    assert!(rect(&laid, f[0], size).0.x < rect(&laid, f[1], size).0.x);

    // Seen from the front, the top of the cube is a line.
    let error =
        uv::project_from_view(&cube, &[f[0], f[4]], front, UvRect::IMAGE, size).unwrap_err();
    assert!(error.contains("de perfil para a câmera"), "{error}");
    let error = uv::project_from_view(&cube, &f[4..5], front, UvRect::IMAGE, size).unwrap_err();
    assert!(error.contains("de perfil para a câmera"), "{error}");
    // The target is a rectangle of the image.
    for target in [
        UvRect::new(Vec2::new(0.5, 0.5), Vec2::new(1.5, 1.)),
        UvRect::new(Vec2::new(0.5, 0.5), Vec2::new(0.5, 1.)),
        UvRect::new(Vec2::new(f32::NAN, 0.5), Vec2::new(0.6, 1.)),
    ] {
        let error = uv::project_from_view(&cube, &f[..1], front, target, size).unwrap_err();
        assert!(error.contains("área de destino"), "{error}");
    }
    let error = uv::project_from_view(&cube, &[], front, UvRect::IMAGE, size).unwrap_err();
    assert!(error.contains("Selecione as faces"), "{error}");
    let error = uv::project_from_view(&cube, &[9999], front, UvRect::IMAGE, size).unwrap_err();
    assert!(error.contains("não existe mais"), "{error}");
    let error = uv::project_from_view(&cube, &f[..1], Mat4::ZERO, UvRect::IMAGE, size).unwrap_err();
    assert!(error.contains("de perfil"), "{error}");

    // The target to offer is where the faces are now, or the whole image.
    let now = uv::projection_target(&cube, &f[..1]);
    near(now.min, Vec2::ZERO, 1e-6);
    near(now.max, Vec2::new(1. / 3., 0.5), 1e-6);
    let two = uv::projection_target(&cube, &[f[0], f[4]]);
    near(two.max, Vec2::new(2. / 3., 1.), 1e-6);
    let line = quad([0.25, 0.5], [0.75, 0.5]);
    assert_eq!(
        uv::projection_target(&line, &face_ids(&line)),
        UvRect::IMAGE
    );
    assert_eq!(uv::projection_target(&cube, &[9999]), UvRect::IMAGE);
    // In its own place, the projected face fits its cell.
    let laid = uv::project_from_view(&cube, &f[..1], front, now, [96, 64]).unwrap();
    let (corner, extent) = rect(&laid, f[0], [96, 64]);
    near(corner, Vec2::ZERO, 1e-4);
    near(extent, Vec2::splat(32.), 1e-4);
}

/// Whether a pixel of `a` is within `gap` pixels of one of `b`, corners included.
fn closer_than(
    mesh: &EditableMesh,
    a: &[ComponentId],
    b: &[ComponentId],
    size: [u32; 2],
    gap: i64,
) -> bool {
    let (ours, theirs) = (
        face_mask(mesh, a, size).unwrap(),
        face_mask(mesh, b, size).unwrap(),
    );
    ours.pixels().any(|[x, y]| {
        (-gap..=gap).any(|dy| {
            (-gap..=gap).any(|dx| {
                let (nx, ny) = (i64::from(x) + dx, i64::from(y) + dy);
                nx >= 0 && ny >= 0 && theirs.contains(nx as u32, ny as u32)
            })
        })
    })
}

#[test]
fn auto_layout_matches_the_density_of_the_rest_and_keeps_clear_of_it() {
    let (piece, walls, size) = extruded();
    let rest: Vec<ComponentId> = face_ids(&piece)
        .into_iter()
        .filter(|face| !walls.contains(face))
        .collect();
    let around = uv::texel_density(&piece, &rest, size).unwrap();
    // The faces of the cube take a third of 256 pixels by half of them for one unit.
    assert!(
        (around - (256f32 / 3. * 128.).sqrt()).abs() < 1e-2,
        "{around}"
    );
    let laid = uv::auto_layout(&piece, &walls, size, None).unwrap();
    only_uvs_changed(&piece, &laid.mesh);
    assert_eq!(uv::changed_faces(&piece, &laid.mesh), walls);
    // With room to spare, the walls come out at the density aimed at: that of the rest.
    assert_eq!((laid.density, laid.wanted), (around, Some(around)));
    let after = uv::texel_density(&laid.mesh, &walls, size).unwrap();
    assert!((after - around).abs() < around * 1e-4, "{after} {around}");
    for wall in &walls {
        // Flat and at its real size: one unit by half a unit, upright.
        let (corner, extent) = rect(&laid.mesh, *wall, size);
        near(extent, Vec2::new(around, around * 0.5), 1e-2);
        near(corner, corner.round(), 1e-4);
        let face = laid.mesh.face(*wall).unwrap();
        let at = corners(&laid.mesh, *wall, size);
        let top = face
            .corners
            .iter()
            .zip(&at)
            .filter(|(corner, _)| laid.mesh.position(corner.vertex).unwrap().y > 0.9)
            .map(|(_, at)| at.y)
            .collect::<Vec<_>>();
        assert_eq!(top.len(), 2);
        assert!(top.iter().all(|y| (y - corner.y).abs() < 1e-3));
        // Clear of the faces that were not chosen and of the other walls, gutter included.
        assert!(!closer_than(
            &laid.mesh,
            &[*wall],
            &rest,
            size,
            i64::from(atlas::SHEET_GUTTER)
        ));
        let others: Vec<_> = walls.iter().copied().filter(|w| w != wall).collect();
        assert!(!closer_than(
            &laid.mesh,
            &[*wall],
            &others,
            size,
            i64::from(atlas::SHEET_GUTTER)
        ));
    }
    assert_eq!(uv::overlapping_faces(&laid.mesh, size).unwrap(), []);
    // A density of one's own.
    let small = uv::auto_layout(&piece, &walls, size, Some(32.)).unwrap();
    assert_eq!((small.density, small.wanted), (32., Some(32.)));
    for wall in &walls {
        near(rect(&small.mesh, *wall, size).1, Vec2::new(32., 16.), 1e-3);
    }
    for density in [0., -4., f32::NAN, f32::INFINITY] {
        let error = uv::auto_layout(&piece, &walls, size, Some(density)).unwrap_err();
        assert!(error.contains("densidade"), "{error}");
    }
    let error = uv::auto_layout(&piece, &[], size, None).unwrap_err();
    assert!(error.contains("Selecione as faces"), "{error}");
    let error = uv::auto_layout(&piece, &[9999], size, None).unwrap_err();
    assert!(error.contains("não existe mais"), "{error}");
}

#[test]
fn auto_layout_on_a_full_atlas_lays_the_faces_out_smaller() {
    // The atlas of the cube fills its image: with the gutter, the cell a face leaves is too
    // small for the same face at the density of the others. It comes out smaller, a tenth
    // less at each try, and tells the density it aimed at.
    let cube = shape(Primitive::Cube);
    let f = face_ids(&cube);
    let size = [256, 256];
    let around = uv::texel_density(&cube, &f[1..], size).unwrap();
    let laid = uv::auto_layout(&cube, &f[..1], size, None).unwrap();
    only_uvs_changed(&cube, &laid.mesh);
    assert_eq!(uv::changed_faces(&cube, &laid.mesh), f[..1]);
    assert_eq!(laid.wanted, Some(around));
    assert!(laid.density < around, "{} {around}", laid.density);
    // 105 pixels, then 95 and 85, do not fit the 83 that are free across; 77 do.
    assert!((laid.density - around * 0.9f32.powi(3)).abs() < 1e-3);
    let (corner, extent) = rect(&laid.mesh, f[0], size);
    near(corner, Vec2::ZERO, 1e-4);
    near(extent, Vec2::splat(laid.density), 1e-3);
    let measured = uv::texel_density(&laid.mesh, &f[..1], size).unwrap();
    assert!((measured - laid.density).abs() < 1e-3);
    assert_eq!(uv::overlapping_faces(&laid.mesh, size).unwrap(), []);
    assert!(!closer_than(
        &laid.mesh,
        &f[..1],
        &f[1..],
        size,
        i64::from(atlas::SHEET_GUTTER)
    ));
    // Two faces at once share the room they leave, smaller still.
    let two = uv::auto_layout(&cube, &[f[0], f[4]], size, None).unwrap();
    only_uvs_changed(&cube, &two.mesh);
    assert!(two.density < two.wanted.unwrap());
    assert_eq!(uv::overlapping_faces(&two.mesh, size).unwrap(), []);
    let others = [f[1], f[2], f[3], f[5]];
    assert!(!closer_than(&two.mesh, &[f[0], f[4]], &others, size, 2));
    assert!(!closer_than(&two.mesh, &f[..1], &f[4..5], size, 2));

    // A density asked for is that one or none.
    for density in [1000., around] {
        assert!(
            uv::auto_layout(&cube, &f[..1], size, Some(density))
                .unwrap_err()
                .starts_with(NO_ROOM)
        );
    }
    let size = [96, 64];
    let laid = uv::auto_layout(&cube, &f[..1], size, Some(24.)).unwrap();
    only_uvs_changed(&cube, &laid.mesh);
    let (corner, extent) = rect(&laid.mesh, f[0], size);
    assert_eq!((corner, extent), (Vec2::ZERO, Vec2::splat(24.)));
    assert!(!closer_than(&laid.mesh, &f[..1], &f[1..], size, 2));
    assert!(uv::auto_layout(&cube, &f[..1], size, Some(30.)).is_ok());
    assert!(
        uv::auto_layout(&cube, &f[..1], size, Some(31.))
            .unwrap_err()
            .starts_with(NO_ROOM)
    );
    // Without one, the 32 pixels of the others become the 29 that fit.
    let laid = uv::auto_layout(&cube, &f[..1], size, None).unwrap();
    assert!((laid.wanted.unwrap() - 32.).abs() < 1e-3);
    assert!((laid.density - 28.8).abs() < 1e-3);

    // Only when nothing fits, down to one pixel, is the layout refused: here the other face
    // shows the whole image.
    let mut data = sheet(2, 1, [0., 0.], [1., 1.]).data().clone();
    for corner in &mut data.faces[1].corners {
        corner.uv[0] = (corner.uv[0] - 0.5) * 2.;
    }
    let full = EditableMesh::new(data).unwrap();
    let tiles = face_ids(&full);
    assert!(
        uv::auto_layout(&full, &tiles[..1], [64, 64], None)
            .unwrap_err()
            .starts_with(NO_ROOM)
    );
}

/// A density asked for that does not fit is refused with what the islands ask for at it, in
/// pixels, the room the image has and the largest density that fits there, checked: an agent
/// that laid out a tube 0.168 long at 2000 pixels per unit on an image of 256 read only that
/// there was no room, and tried sizes blind.
#[test]
fn a_density_that_does_not_fit_tells_the_sizes_and_the_density_that_fits() {
    let cube = shape(Primitive::Cube);
    let f = face_ids(&cube);
    // Each face of the cube, 1 unit a side, is 300 pixels a side at 300: more than the image.
    let error = uv::auto_layout(&cube, &f, [256, 256], Some(300.)).unwrap_err();
    let (head, fits) = error
        .split_once(" Elas cabem a ")
        .unwrap_or_else(|| panic!("{error}"));
    assert_eq!(
        head,
        "Não há espaço livre na textura para essas faces a 300 pixels por unidade: uma das 6 \
         ilhas pede 300 × 300 pixels, mais que a textura de 256 × 256."
    );
    let (fits, tail) = fits.split_once(' ').unwrap();
    assert_eq!(
        tail,
        "pixels por unidade; use essa densidade, aumente o tamanho da textura ou escolha menos \
         faces."
    );
    // A whole number, checked to fit, and about the largest: not a tenth below what fits.
    let fits: f32 = fits.parse().unwrap();
    assert_eq!(fits, fits.floor());
    let laid = uv::auto_layout(&cube, &f, [256, 256], Some(fits)).unwrap();
    assert_eq!(uv::overlapping_faces(&laid.mesh, [256, 256]).unwrap(), []);
    let free = uv::auto_layout(&cube, &f, [256, 256], None).unwrap();
    assert!(fits >= free.density * 0.99, "{fits} {}", free.density);

    // One face, where the others leave a room 30 pixels tall: it fits at 30 and no more.
    let size = [96, 64];
    let error = uv::auto_layout(&cube, &f[..1], size, Some(31.)).unwrap_err();
    assert!(
        error.starts_with(
            "Não há espaço livre na textura para essas faces a 31 pixels por unidade: a ilha \
             pede 961 pixels (31 × 31), sem contar os 2 pixels de folga em volta dela, e a \
             textura de 96 × 64 tem "
        ) && error.ends_with(
            " pixels livres. Ela cabe a 30 pixels por unidade; use essa densidade, aumente o \
             tamanho da textura ou escolha menos faces."
        ),
        "{error}"
    );
    // A density under ten pixels per unit is written with its hundredths.
    let error = uv::auto_layout(&cube, &f, [16, 16], Some(50.)).unwrap_err();
    let fits: f32 = error
        .split_once(" Elas cabem a ")
        .and_then(|(_, rest)| rest.split_once(' '))
        .map(|(fits, _)| fits.replace(',', "."))
        .unwrap_or_else(|| panic!("{error}"))
        .parse()
        .unwrap();
    assert!(
        fits < 10. && ((fits * 100.).round() - fits * 100.).abs() < 1e-3,
        "{error}"
    );
    assert!(uv::auto_layout(&cube, &f, [16, 16], Some(fits)).is_ok());

    // Islands that each fit the image but not all together: the pixels they ask for leave out
    // the gutter, and the message says so.
    let error = uv::auto_layout(&cube, &f, [256, 256], Some(120.)).unwrap_err();
    assert!(
        error.contains(
            "as 6 ilhas pedem 86400 pixels (a maior, 120 × 120), sem contar os 2 pixels de folga \
             em volta de cada uma, e a textura de 256 × 256 tem 65536 pixels livres. Elas cabem a "
        ),
        "{error}"
    );
    // A density thousands of times what fits still gets the one that fits, and one far past
    // what a number of pixels holds is refused in words, not by overflowing.
    let error = uv::auto_layout(&cube, &f, [256, 256], Some(100_000.)).unwrap_err();
    let fits: f32 = error
        .split_once(" Elas cabem a ")
        .and_then(|(_, rest)| rest.split_once(' '))
        .map(|(fits, _)| fits.replace(',', "."))
        .unwrap_or_else(|| panic!("{error}"))
        .parse()
        .unwrap();
    assert!(fits >= free.density * 0.99, "{error}");
    assert!(uv::auto_layout(&cube, &f, [256, 256], Some(fits)).is_ok());
    let error = uv::auto_layout(&cube, &f, [256, 256], Some(1e10)).unwrap_err();
    assert!(
        error.contains(
            "uma das 6 ilhas pede 10000000000 × 10000000000 pixels, mais que a textura de \
             256 × 256. Elas cabem a "
        ),
        "{error}"
    );
}

#[test]
fn auto_layout_of_a_whole_piece_takes_the_largest_density_that_fits() {
    let cube = shape(Primitive::Cube);
    let f = face_ids(&cube);
    for size in [[64, 64], [512, 256]] {
        let laid = uv::auto_layout(&cube, &f, size, None).unwrap();
        only_uvs_changed(&cube, &laid.mesh);
        // Six squares of one size, each an island, none on another; no density to match.
        assert_eq!(laid.wanted, None);
        assert_eq!(uv::islands(&laid.mesh).len(), 6);
        assert_eq!(uv::overlapping_faces(&laid.mesh, size).unwrap(), []);
        for face in &f {
            let (corner, extent) = rect(&laid.mesh, *face, size);
            near(extent, Vec2::splat(laid.density), 1e-3);
            near(corner, corner.round(), 1e-4);
            for length in sides(&laid.mesh, *face, size) {
                assert!((length - laid.density).abs() < 1e-3);
            }
            let others: Vec<_> = f.iter().copied().filter(|other| other != face).collect();
            assert!(!closer_than(&laid.mesh, &[*face], &others, size, 2));
        }
        let density = uv::texel_density(&laid.mesh, &f, size).unwrap();
        assert!((density - laid.density).abs() < 1e-3);
        // It uses the room: a density a quarter larger no longer fits.
        assert!(
            uv::auto_layout(&cube, &f, size, Some(laid.density * 1.25))
                .unwrap_err()
                .starts_with(NO_ROOM)
        );
    }
    // Upright: the top of each wall of the cube is at the top of its square.
    let laid = uv::auto_layout(&cube, &f, [64, 64], None).unwrap().mesh;
    for face in &f[..4] {
        let (corner, _) = rect(&laid, *face, [64, 64]);
        for (at, pixel) in
            laid.face(*face)
                .unwrap()
                .corners
                .iter()
                .zip(corners(&laid, *face, [64, 64]))
        {
            let high = laid.position(at.vertex).unwrap().y > 0.;
            assert_eq!(high, (pixel.y - corner.y).abs() < 1e-3);
        }
    }

    // Faces on one plane that share edges are laid out together, joined.
    let floor = sheet(2, 2, [0., 0.], [1., 1.]);
    let tiles = face_ids(&floor);
    let laid = uv::auto_layout(&floor, &tiles, [64, 64], Some(40.)).unwrap();
    only_uvs_changed(&floor, &laid.mesh);
    let islands = uv::islands(&laid.mesh);
    assert_eq!(islands.len(), 1);
    near(islands[0].bounds.size() * 64., Vec2::splat(40.), 1e-3);
    for tile in &tiles {
        for length in sides(&laid.mesh, *tile, [64, 64]) {
            assert!((length - 20.).abs() < 1e-3);
        }
    }
    // Two of them that only touch at a corner are two islands.
    let diagonal = [tiles[0], tiles[3]];
    let laid = uv::auto_layout(&floor, &diagonal, [64, 64], Some(8.)).unwrap();
    assert_eq!(uv::changed_faces(&floor, &laid.mesh), diagonal);
    let first = uv::island_of(&laid.mesh, tiles[0]).unwrap();
    assert_eq!(first.faces, [tiles[0]]);
}

#[test]
fn rectangles_are_placed_in_the_free_room_of_an_image() {
    // The first eight columns are taken.
    let size = [32, 16];
    let mut taken = vec![false; 32 * 16];
    for y in 0..16 {
        taken[y * 32..y * 32 + 8].fill(true);
    }
    let sizes = [[4, 4], [6, 10], [4, 4]];
    let places = atlas::place(size, &taken, &sizes, 2).unwrap();
    // The tallest first, two pixels from what is taken; then the others, two pixels apart.
    assert_eq!(places, [[18, 0], [10, 0], [24, 0]]);
    assert_eq!(
        atlas::place(size, &taken, &sizes, 0).unwrap(),
        [[14, 0], [8, 0], [18, 0]]
    );
    // When a row is full the next ones are used.
    let many = [[10, 5]; 4];
    assert_eq!(
        atlas::place(size, &taken, &many, 2).unwrap(),
        [[10, 0], [22, 0], [10, 7], [22, 7]]
    );
    assert_eq!(atlas::place(size, &taken, &[[10, 5]; 5], 2), None);
    assert_eq!(atlas::place(size, &taken, &[[23, 4]], 2), None);
    assert_eq!(
        atlas::place(size, &taken, &[[22, 16]], 2).unwrap(),
        [[10, 0]]
    );
    assert_eq!(atlas::place(size, &taken, &[[4, 17]], 2), None);
    assert_eq!(atlas::place(size, &taken, &[[0, 4]], 2), None);
    assert_eq!(atlas::place(size, &taken[1..], &[[4, 4]], 2), None);
    assert_eq!(
        atlas::place(size, &taken, &[], 2).unwrap(),
        Vec::<[u32; 2]>::new()
    );
    // A pixel taken in the middle keeps its gutter all around.
    let mut dot = vec![false; 16 * 16];
    dot[5 * 16 + 5] = true;
    assert_eq!(
        atlas::place([16, 16], &dot, &[[8, 8], [3, 3]], 2).unwrap(),
        [[8, 0], [0, 0]]
    );
}

#[test]
fn overlaps_are_found_between_islands_and_only_there() {
    let cube = shape(Primitive::Cube);
    let f = face_ids(&cube);
    // Cells of whole pixels: the faces touch and share nothing.
    assert_eq!(uv::overlapping_faces(&cube, [96, 64]).unwrap(), []);
    // A hundred pixels do not divide in three: the line between two cells crosses a column of
    // pixels that both faces show. They still only touch, and no centre is inside both.
    assert_eq!(uv::overlapping_faces(&cube, [100, 100]).unwrap(), []);
    // No ready-made shape is told, whatever the size of the image.
    for primitive in [
        Primitive::Rectangle,
        Primitive::Circle,
        Primitive::Sprite,
        Primitive::Cube,
        Primitive::Sphere,
        Primitive::Cylinder,
        Primitive::Plane,
        Primitive::Pyramid,
        Primitive::Cone,
        Primitive::Tube,
        Primitive::Torus,
        Primitive::Disc,
        Primitive::Icosphere,
        Primitive::BeveledCube,
    ] {
        let mesh = shape(primitive);
        for size in [[100, 100], [256, 256], [512, 256]] {
            assert_eq!(
                uv::overlapping_faces(&mesh, size).unwrap(),
                [],
                "{primitive:?} {size:?}"
            );
        }
    }
    // One face moved onto another.
    let size = [96, 64];
    let stacked = uv::translate(
        &cube,
        &UvSelection::from_faces(&cube, &f[5..]),
        Vec2::new(-1. / 3., 0.),
        size,
    )
    .unwrap();
    assert_eq!(
        uv::overlapping_faces(&stacked, size).unwrap(),
        [uv::Overlap {
            faces: [f[4], f[5]],
            pixels: 32 * 32
        }]
    );
    // Half onto it and half onto the next: both are told, with what each shares.
    let between = uv::translate(
        &cube,
        &UvSelection::from_faces(&cube, &f[5..]),
        Vec2::new(-0.5, 0.),
        size,
    )
    .unwrap();
    assert_eq!(
        uv::overlapping_faces(&between, size).unwrap(),
        [
            uv::Overlap {
                faces: [f[3], f[5]],
                pixels: 16 * 32
            },
            uv::Overlap {
                faces: [f[4], f[5]],
                pixels: 16 * 32
            }
        ]
    );
    // By a pixel and a half: one column of centres is inside both.
    let edge = uv::translate(
        &cube,
        &UvSelection::from_faces(&cube, &f[5..]),
        Vec2::new(-1.5 / 96., 0.),
        size,
    )
    .unwrap();
    assert_eq!(
        uv::overlapping_faces(&edge, size).unwrap(),
        [uv::Overlap {
            faces: [f[4], f[5]],
            pixels: 32
        }]
    );
    // The seam of the cylinder is at the borders of the image: nothing crosses.
    let cylinder = shape(Primitive::Cylinder);
    assert_eq!(uv::overlapping_faces(&cylinder, [64, 64]).unwrap(), []);
    // The cells an atlas gives new faces keep clear of everything, and the atlas that was
    // there, on a third of 512 pixels, is not told either.
    let (piece, _, size) = extruded();
    for size in [size, [100, 100], [512, 256]] {
        assert_eq!(uv::overlapping_faces(&piece, size).unwrap(), [], "{size:?}");
    }
    assert!(uv::overlapping_faces(&cube, [0, 64]).is_err());

    // Two faces that share a line through the centres of a column of pixels, without being
    // joined along it: two islands that touch, and nothing to tell.
    let size = [64, 64];
    let pair = sheet(2, 1, [0., 0.], [63. / 64., 1.]);
    let t = face_ids(&pair);
    let second = UvSelection::from_faces(&pair, &t[1..]);
    let apart = uv::mirror(&pair, &second, Flip::Vertical, None, size).unwrap();
    assert_eq!(uv::islands(&apart).len(), 2);
    assert_eq!(uv::overlapping_faces(&apart, size).unwrap(), []);
    // Folded over its neighbour along the edge that joins them, a face is still of the same
    // island: its own faces are never told.
    let pair = sheet(2, 1, [0., 0.], [1., 1.]);
    let mut data = pair.data().clone();
    for corner in &mut data.faces[1].corners {
        if corner.uv[0] > 0.75 {
            corner.uv[0] = 0.;
        }
    }
    let folded = EditableMesh::new(data).unwrap();
    assert_eq!(uv::islands(&folded).len(), 1);
    assert_eq!(uv::overlapping_faces(&folded, size).unwrap(), []);
    // Moved onto it instead, as an island of its own, it is.
    let second = UvSelection::from_faces(&pair, &t[1..]);
    let stacked = uv::translate(&pair, &second, Vec2::new(-0.5, 0.), size).unwrap();
    assert_eq!(uv::islands(&stacked).len(), 2);
    assert_eq!(
        uv::overlapping_faces(&stacked, size).unwrap(),
        [uv::Overlap {
            faces: [t[0], t[1]],
            pixels: 32 * 64
        }]
    );
}

#[test]
fn islands_on_one_another_are_told_in_groups_and_taken_apart() {
    let size = [128, 64];
    // Four faces of 16 pixels in a row, joined, at the top-left corner.
    let row = sheet(4, 1, [0., 0.], [0.5, 0.25]);
    let f = face_ids(&row);
    for (index, face) in f.iter().enumerate() {
        let corner = Vec2::new(16. * index as f32, 0.);
        assert_eq!(rect(&row, *face, size), (corner, Vec2::splat(16.)));
    }
    let none = uv::overlapping_faces(&row, size).unwrap();
    assert!(uv::overlap_groups(&row, &none).is_empty());
    let refused = uv::separate_overlaps(&row, size).unwrap_err();
    assert!(refused.contains("Nenhuma ilha ocupa"), "{refused}");

    // The second onto the first, half a pixel off the lines between pixels, and the fourth
    // onto the third, lower: two pairs of islands, each on its own.
    let second = UvSelection::from_faces(&row, &f[1..2]);
    let fourth = UvSelection::from_faces(&row, &f[3..]);
    let stacked = uv::translate(&row, &second, Vec2::new(-12.5 / 128., 0.), size).unwrap();
    let stacked = uv::translate(&stacked, &fourth, Vec2::new(-10. / 128., 4. / 64.), size).unwrap();
    assert_eq!(uv::islands(&stacked).len(), 4);
    let overlaps = uv::overlapping_faces(&stacked, size).unwrap();
    assert_eq!(overlaps.len(), 2);
    let groups = uv::overlap_groups(&stacked, &overlaps);
    let faces: Vec<Vec<Vec<ComponentId>>> = groups
        .iter()
        .map(|group| group.iter().map(|island| island.faces.clone()).collect())
        .collect();
    assert_eq!(
        faces,
        [vec![vec![f[0]], vec![f[1]]], vec![vec![f[2]], vec![f[3]]]]
    );
    // Pairs of another piece, or of faces that are gone, name no island.
    let stray = [uv::Overlap {
        faces: [9_999, f[0]],
        pixels: 4,
    }];
    assert!(uv::overlap_groups(&stacked, &stray).is_empty());

    let apart = uv::separate_overlaps(&stacked, size).unwrap();
    only_uvs_changed(&stacked, &apart);
    assert_eq!(uv::overlapping_faces(&apart, size).unwrap(), []);
    assert_eq!(uv::islands(&apart).len(), 4);
    // The first of each pair stays; the other goes, whole and by whole pixels.
    assert_eq!(uv::changed_faces(&stacked, &apart), [f[1], f[3]]);
    for face in [f[1], f[3]] {
        let (was, is) = (corners(&stacked, face, size), corners(&apart, face, size));
        let by = is[0] - was[0];
        assert!(by.length() >= 16., "{by}");
        near(by, by.round(), 1e-3);
        for (was, is) in was.iter().zip(&is) {
            near(*is - *was, by, 1e-3);
        }
        let (corner, sides) = rect(&apart, face, size);
        assert!(
            corner.cmpge(Vec2::ZERO).all() && (corner + sides).cmple(Vec2::new(128., 64.)).all()
        );
    }
    // The place within the pixels is kept: half a pixel off, as it was.
    near(rect(&apart, f[1], size).0.fract(), Vec2::new(0.5, 0.), 1e-3);
    // No moved island is closer than the gutter to what stayed, nor to the other.
    for (face, others) in [(f[1], [f[0], f[2], f[3]]), (f[3], [f[0], f[2], f[1]])] {
        let (corner, sides) = rect(&apart, face, size);
        for other in others {
            let (at, extent) = rect(&apart, other, size);
            let gap = (corner - (at + extent))
                .max(at - (corner + sides))
                .max_element();
            assert!(
                gap >= atlas::SHEET_GUTTER as f32 - 0.5,
                "{face} and {other}: {gap}"
            );
        }
    }

    // The painting goes along, pixel for pixel, and what stays shown is not emptied.
    let image = busy(128, 64);
    let moved = uv::changed_faces(&stacked, &apart);
    let painted = move_pixels(&image, &stacked, &apart, &moved).unwrap();
    let (corner, _) = rect(&apart, f[3], size);
    let (left, top) = (corner.x as u32, corner.y as u32);
    for y in 0..16 {
        for x in 0..16 {
            assert_eq!(painted.pixel(left + x, top + y), image.pixel(38 + x, 4 + y));
        }
    }
    // The third face still shows the pixels the fourth lay on; the rest of them is emptied,
    // but where an island that moved landed.
    let landed = face_mask(&apart, &moved, size).unwrap();
    for y in 4..20 {
        for x in 38..54 {
            if landed.contains(x, y) {
                continue;
            }
            let kept = x < 48 && y < 16;
            let expected = if kept { image.pixel(x, y) } else { CLEAR };
            assert_eq!(painted.pixel(x, y), expected, "{x} {y}");
        }
    }

    // A third island on two of the others joins them in one group: only the first stays. The
    // fourth is left alone on the image, and is in no group.
    let third = UvSelection::from_faces(&stacked, &f[2..3]);
    let piled = uv::translate(&stacked, &third, Vec2::new(-24. / 128., 0.), size).unwrap();
    let overlaps = uv::overlapping_faces(&piled, size).unwrap();
    let groups = uv::overlap_groups(&piled, &overlaps);
    assert_eq!(groups.len(), 1);
    let grouped: Vec<ComponentId> = groups[0]
        .iter()
        .flat_map(|island| island.faces.clone())
        .collect();
    assert_eq!(grouped, f[..3]);
    let apart = uv::separate_overlaps(&piled, size).unwrap();
    assert_eq!(uv::changed_faces(&piled, &apart), f[1..3]);
    assert_eq!(uv::overlapping_faces(&apart, size).unwrap(), []);

    // An atlas with no room refuses, and the piece is as it was.
    let cube = shape(Primitive::Cube);
    let c = face_ids(&cube);
    let full = uv::translate(
        &cube,
        &UvSelection::from_faces(&cube, &c[5..]),
        Vec2::new(-1. / 3., 0.),
        [96, 64],
    )
    .unwrap();
    let copy = full.data().clone();
    let refused = uv::separate_overlaps(&full, [96, 64]).unwrap_err();
    assert!(
        refused.contains("Não há espaço livre na textura para separar"),
        "{refused}"
    );
    assert_eq!(full.data(), &copy);
    assert!(uv::separate_overlaps(&full, [0, 64]).is_err());
}

#[test]
fn a_few_thousand_faces_are_laid_out_and_checked_for_overlaps() {
    let ball = primitives::generate(
        Primitive::Icosphere,
        8,
        Parameters {
            subdivisions: 5,
            ..Default::default()
        },
    )
    .unwrap();
    let faces = face_ids(&ball);
    assert_eq!(faces.len(), 5120);
    let size = [1024, 512];
    // As it is made, the ball is one island: nothing to warn about.
    assert_eq!(uv::islands(&ball).len(), 1);
    assert_eq!(uv::overlapping_faces(&ball, size).unwrap(), []);
    // Every triangle as an island of its own, at one density, none on another.
    let laid = uv::auto_layout(&ball, &faces, size, None).unwrap();
    only_uvs_changed(&ball, &laid.mesh);
    assert_eq!(uv::islands(&laid.mesh).len(), 5120);
    assert_eq!(uv::overlapping_faces(&laid.mesh, size).unwrap(), []);
    let density = uv::texel_density(&laid.mesh, &faces, size).unwrap();
    assert!((density - laid.density).abs() < laid.density * 1e-3);
    // Around the poles of a fine sphere the faces turn very little at each edge. Those laid
    // out together all look the way the first of them does: turn after turn never adds up to
    // a cap flattened onto one plane.
    let fine = primitives::generate(
        Primitive::Sphere,
        96,
        Parameters {
            latitude: 48,
            ..Default::default()
        },
    )
    .unwrap();
    let faces = face_ids(&fine);
    let laid = uv::auto_layout(&fine, &faces, size, None).unwrap();
    only_uvs_changed(&fine, &laid.mesh);
    let islands = uv::islands(&laid.mesh);
    assert!(islands.len() < faces.len() && islands.len() > faces.len() / 2);
    let prepared = fine.prepared();
    let looks = |face: &ComponentId| prepared.face_normals[prepared.faces[face]];
    for island in &islands {
        let first = looks(&island.faces[0]);
        assert!(
            island
                .faces
                .iter()
                .all(|face| first.dot(looks(face)) > 0.9999)
        );
    }
    assert_eq!(uv::overlapping_faces(&laid.mesh, size).unwrap(), []);
}

#[test]
fn the_rows_of_a_face_are_the_pixels_of_its_mask() {
    for primitive in [
        Primitive::Cube,
        Primitive::Cylinder,
        Primitive::Cone,
        Primitive::Sphere,
    ] {
        let mesh = shape(primitive);
        for size in [[64, 64], [100, 37]] {
            let runs = face_runs(&mesh, size).unwrap();
            assert_eq!(
                runs.iter().map(|(face, _)| *face).collect::<Vec<_>>(),
                face_ids(&mesh)
            );
            for (face, runs) in runs {
                let mask = face_mask(&mesh, &[face], size).unwrap();
                let pixels: Vec<[u32; 2]> = runs
                    .iter()
                    .flat_map(|run| (run.first..=run.last).map(|x| [x, run.y]))
                    .collect();
                assert_eq!(pixels, mask.pixels().collect::<Vec<_>>(), "{primitive:?}");
            }
        }
    }
    assert!(face_runs(&shape(Primitive::Cube), [0, 4]).is_err());
}

/// Every pixel of `image` outside the rectangles of `changed` (corner and sides) is as in
/// `original`.
#[track_caller]
fn untouched_outside(original: &PaintImage, image: &PaintImage, changed: &[([u32; 2], [u32; 2])]) {
    for y in 0..image.height {
        for x in 0..image.width {
            let inside = changed.iter().any(|(corner, sides)| {
                (corner[0]..corner[0] + sides[0]).contains(&x)
                    && (corner[1]..corner[1] + sides[1]).contains(&y)
            });
            if !inside {
                assert_eq!(image.pixel(x, y), original.pixel(x, y), "{x} {y}");
            }
        }
    }
}

#[test]
fn the_painting_moves_with_the_faces_pixel_for_pixel() {
    let size = [32, 32];
    let image = busy(32, 32);
    // Eight pixels by six, at (4, 4).
    let piece = quad([4. / 32., 4. / 32.], [12. / 32., 10. / 32.]);
    let faces = face_ids(&piece);
    let selection = all(&piece);

    // A move by whole pixels.
    let delta = uv::snap_delta(Vec2::new(7.2 / 32., 2.9 / 32.), size);
    let moved = uv::translate(&piece, &selection, delta, size).unwrap();
    assert_eq!(uv::changed_faces(&piece, &moved), faces);
    let painted = move_pixels(&image, &piece, &moved, &faces).unwrap();
    for y in 0..6 {
        for x in 0..8 {
            assert_eq!(painted.pixel(11 + x, 7 + y), image.pixel(4 + x, 4 + y));
        }
    }
    // What the face left is empty, and nothing else changed.
    for y in 4..10 {
        for x in 4..12 {
            if x < 11 || y < 7 {
                assert_eq!(painted.pixel(x, y), CLEAR);
            }
        }
    }
    untouched_outside(&image, &painted, &[([4, 4], [8, 6]), ([11, 7], [8, 6])]);

    // A quarter turn, clockwise: the first row becomes the last column.
    let turned = uv::rotate_quarter(&piece, &selection, 1, size).unwrap();
    let (corner, extent) = rect(&turned, faces[0], size);
    assert_eq!((corner, extent), (Vec2::new(5., 3.), Vec2::new(6., 8.)));
    let painted = move_pixels(&image, &piece, &turned, &faces).unwrap();
    for y in 0..6 {
        for x in 0..8 {
            assert_eq!(painted.pixel(5 + 5 - y, 3 + x), image.pixel(4 + x, 4 + y));
        }
    }
    for y in 4..10 {
        for x in 4..12 {
            if !(5..11).contains(&x) {
                assert_eq!(painted.pixel(x, y), CLEAR);
            }
        }
    }
    untouched_outside(&image, &painted, &[([4, 4], [8, 6]), ([5, 3], [6, 8])]);
    // And back: the painting is what it was where the face is, with the room around it empty.
    let back = uv::rotate_quarter(&turned, &selection, -1, size).unwrap();
    let again = move_pixels(&painted, &turned, &back, &faces).unwrap();
    for y in 4..10 {
        for x in 4..12 {
            assert_eq!(again.pixel(x, y), image.pixel(x, y));
        }
    }

    // A mirror, each way: the same pixels in the other order, none lost.
    for (flip, across) in [(Flip::Horizontal, true), (Flip::Vertical, false)] {
        let mirrored = uv::mirror(&piece, &selection, flip, None, size).unwrap();
        let painted = move_pixels(&image, &piece, &mirrored, &faces).unwrap();
        for y in 0..6 {
            for x in 0..8 {
                let from = if across {
                    [11 - x, 4 + y]
                } else {
                    [4 + x, 9 - y]
                };
                assert_eq!(painted.pixel(4 + x, 4 + y), image.pixel(from[0], from[1]));
            }
        }
        untouched_outside(&image, &painted, &[([4, 4], [8, 6])]);
    }

    // No face, or a face that did not move: the picture as it was.
    assert_eq!(move_pixels(&image, &piece, &moved, &[]).unwrap(), image);
    assert_eq!(move_pixels(&image, &piece, &piece, &faces).unwrap(), image);
}

#[test]
fn a_slanted_face_takes_its_rim_along() {
    let size = [64, 64];
    let image = busy(64, 64);
    let piece = quad([0.25, 0.25], [0.5, 0.5]);
    let faces = face_ids(&piece);
    let selection = all(&piece);
    let slanted = uv::rotate(&piece, &selection, 0.5, None, size).unwrap();
    let delta = uv::snap_delta(Vec2::new(5.2 / 64., -2.9 / 64.), size);
    let moved = uv::translate(&slanted, &selection, delta, size).unwrap();
    let (was, is) = (
        face_mask(&slanted, &faces, size).unwrap(),
        face_mask(&moved, &faces, size).unwrap(),
    );
    assert_eq!(was.count(), is.count());
    let painted = move_pixels(&image, &slanted, &moved, &faces).unwrap();
    // Every pixel the face showed, the ones its sides only cross too, is five pixels to the
    // right and three up.
    for [x, y] in was.pixels() {
        assert!(is.contains(x + 5, y - 3));
        assert_eq!(painted.pixel(x + 5, y - 3), image.pixel(x, y), "{x} {y}");
        if !is.contains(x, y) {
            assert_eq!(painted.pixel(x, y), CLEAR);
        }
    }
    for y in 0..64 {
        for x in 0..64 {
            if !was.contains(x, y) && !is.contains(x, y) {
                assert_eq!(painted.pixel(x, y), image.pixel(x, y));
            }
        }
    }
}

#[test]
fn what_a_face_leaves_is_emptied_unless_another_face_still_shows_it() {
    let cube = shape(Primitive::Cube);
    let f = face_ids(&cube);
    let size = [96, 64];
    let image = busy(96, 64);
    // The bottom face goes onto the top face's cell, one cell to the left.
    let stacked = uv::translate(
        &cube,
        &UvSelection::from_faces(&cube, &f[5..]),
        Vec2::new(-1. / 3., 0.),
        size,
    )
    .unwrap();
    let painted = move_pixels(&image, &cube, &stacked, &f[5..]).unwrap();
    for y in 32..64 {
        for x in 32..64 {
            // Its painting is drawn over the top face's, and its own cell is left empty.
            assert_eq!(painted.pixel(x, y), image.pixel(x + 32, y));
            assert_eq!(painted.pixel(x + 32, y), CLEAR);
        }
    }
    untouched_outside(&image, &painted, &[([32, 32], [64, 32])]);

    // And back to its cell: the top face still shows the pixels it leaves, so they stay.
    let back = move_pixels(&painted, &stacked, &cube, &f[5..]).unwrap();
    for y in 32..64 {
        for x in 32..64 {
            assert_eq!(back.pixel(x, y), painted.pixel(x, y));
            assert_eq!(back.pixel(x + 32, y), painted.pixel(x, y));
        }
    }
    untouched_outside(&painted, &back, &[([64, 32], [32, 32])]);

    // A face of an island moved alone: the neighbours keep the column they share with it.
    let size = [100, 100];
    let image = busy(100, 100);
    let down = uv::translate(
        &cube,
        &UvSelection::from_faces(&cube, &f[3..4]),
        Vec2::new(0., 0.),
        size,
    )
    .unwrap();
    assert_eq!(move_pixels(&image, &cube, &down, &f[3..4]).unwrap(), image);
    // To half its size, towards a point that is the centre of a pixel.
    let shrunk = uv::scale(
        &cube,
        &UvSelection::from_faces(&cube, &f[3..4]),
        Vec2::splat(0.5),
        Some(Vec2::new(0.165, 0.755)),
        size,
    )
    .unwrap();
    let painted = move_pixels(&image, &cube, &shrunk, &f[3..4]).unwrap();
    let kept = face_mask(&cube, &f[4..5], size).unwrap();
    let left = face_mask(&cube, &f[3..4], size).unwrap();
    let now = face_mask(&shrunk, &f[3..4], size).unwrap();
    for [x, y] in left.pixels() {
        if kept.contains(x, y) {
            // Column 33, which the top face's cell also shows.
            assert_eq!((x, painted.pixel(x, y)), (33, image.pixel(x, y)));
        } else if !now.contains(x, y) {
            assert_eq!(painted.pixel(x, y), CLEAR);
        }
    }
    // The face now goes from (8.25, 62.75) to (24.92, 87.75): each pixel whose centre it
    // holds shows one of every two it showed, twice as far from the pivot.
    assert_eq!(now.bounds(), Some([8, 62, 24, 87]));
    for [x, y] in now.pixels().filter(|[_, y]| *y > 62) {
        assert_eq!(
            painted.pixel(x, y),
            image.pixel(2 * x - 16, 2 * y - 75),
            "{x} {y}"
        );
    }
    // Of the row above, the face covers the lower quarter: the centre of that part comes from
    // the first row the face had, not from the face that was above it.
    for x in 8..=24 {
        let near_by = (-1..=2).map(|step| image.pixel((2 * x as i32 - 16 + step) as u32, 50));
        assert!(
            near_by.into_iter().any(|c| c == painted.pixel(x, 62)),
            "{x}"
        );
    }

    // The two versions have to be the same piece.
    let other = shape(Primitive::Cylinder);
    for error in [
        move_pixels(&image, &cube, &other, &f[..1]).unwrap_err(),
        move_pixels(&image, &cube, &cube, &[9999]).unwrap_err(),
    ] {
        assert!(error.contains("não existe nas duas versões"), "{error}");
    }
    let flipped = operations::flip(
        &cube,
        &Selection {
            mode: Mode::Face,
            ids: vec![f[0]],
            through: false,
        },
    )
    .unwrap()
    .mesh;
    let error = move_pixels(&image, &cube, &flipped, &f[..1]).unwrap_err();
    assert!(error.contains("forma da peça mudou"), "{error}");
    assert!(move_pixels(&image, &cube, &flipped, &f[1..]).is_ok());
}

#[test]
fn every_edit_leaves_a_valid_piece_with_its_shape_untouched() {
    let (piece, walls, size) = extruded();
    let faces = face_ids(&piece);
    let front = Mat4::look_at_rh(Vec3::new(0., 0., 5.), Vec3::ZERO, Vec3::Y);
    let wall = UvSelection::from_faces(&piece, &walls[..1]);
    let wide = UvSelection::from_islands(&piece, &faces[..1]);
    let free = UvRect::new(Vec2::new(0.6, 0.6), Vec2::new(0.9, 0.9));
    // The cell of the wall is at the top border, where it has no room to stand up.
    assert!(uv::rotate_quarter(&piece, &wall, 3, size).is_err());
    let lower = uv::translate(&piece, &wall, Vec2::new(0., 0.25), size).unwrap();
    let edits: Vec<EditableMesh> = vec![
        uv::translate(&piece, &wide, Vec2::new(0.25, 0.5), size).unwrap(),
        uv::rotate(&piece, &wall, 0.3, None, size).unwrap(),
        uv::rotate_quarter(&lower, &wall, 3, size).unwrap(),
        uv::scale(&piece, &wall, Vec2::new(2., 0.5), None, size).unwrap(),
        uv::mirror(&piece, &wide, Flip::Vertical, None, size).unwrap(),
        uv::snap_to_pixels(&piece, &all(&piece), size).unwrap().mesh,
        uv::project_from_view(&piece, &faces[..1], front, free, size).unwrap(),
        uv::auto_layout(&piece, &walls, size, None).unwrap().mesh,
        uv::auto_layout(&piece, &faces, size, None).unwrap().mesh,
    ];
    for (index, edit) in edits.iter().enumerate() {
        only_uvs_changed(&piece, edit);
        assert!(
            !uv::changed_faces(&piece, edit).is_empty() || index == 5,
            "edit {index}"
        );
        for corner in edit.data().faces.iter().flat_map(|face| &face.corners) {
            assert!(
                corner.uv.iter().all(|v| (0. ..=1.).contains(v)),
                "edit {index}"
            );
        }
        // The painting follows every one of them.
        let image = busy(64, 64).scaled(size).unwrap();
        let moved = uv::changed_faces(&piece, edit);
        assert!(move_pixels(&image, &piece, edit, &moved).is_ok());
    }
    // A refused edit gives no piece, and the one given is never changed.
    let copy = piece.data().clone();
    assert!(uv::translate(&piece, &wide, Vec2::new(0.9, 0.), size).is_err());
    assert!(uv::scale(&piece, &wall, Vec2::ZERO, None, size).is_err());
    assert_eq!(piece.data(), &copy);
}
