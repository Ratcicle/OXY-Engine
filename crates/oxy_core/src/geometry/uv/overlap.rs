//! Faces of different islands that lie on one another on the image.
use super::{face_triangles, islands::island_indices, pixel, pixels};
use crate::geometry::{ComponentId, EditableMesh};
use glam::DVec2;

/// How far inside a face, in pixels, the centre of a pixel must be for the face to hold it:
/// what painting resolves of a pixel, and far more than the rounding of a UV. A centre on a
/// line two islands share, or closer to it than this, is held by neither of them.
pub const CENTRE_MARGIN: f64 = 1. / 256.;

/// How far apart, in pixels, two triangles of a face may end and begin along a row and still
/// be one stretch: the rounding of the same edge worked out from either of its ends.
const MEET: f64 = 1e-9;

/// Twice the area on the image, in square pixels, under which a triangle is a line or a point
/// and holds no centre.
const NO_AREA: f64 = 1e-12;

/// Two faces of different islands that lie on one another, the first of the two in the order
/// of the piece first, and the pixels whose centre both hold: painting one paints the other
/// there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overlap {
    pub faces: [ComponentId; 2],
    pub pixels: usize,
}

/// Pixels side by side on one row, from the column `first` to `last`, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    y: u32,
    first: u32,
    last: u32,
}

/// From where to where, across, a triangle goes at the height `y`; nothing when it is not there.
fn extent(triangle: [DVec2; 3], y: f64) -> Option<(f64, f64)> {
    let mut range: Option<(f64, f64)> = None;
    let mut take = |x: f64| {
        range = Some(range.map_or((x, x), |(left, right)| (left.min(x), right.max(x))));
    };
    for (index, a) in triangle.iter().enumerate() {
        let b = triangle[(index + 1) % 3];
        if a.y == y {
            take(a.x);
        }
        if (a.y - y) * (b.y - y) < 0. {
            take(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
        }
    }
    range
}

/// The stretches the triangles of a face cover at the height `y`, from the left, with those
/// that meet made one: the line between two triangles of a face is inside the face.
fn stretches(triangles: &[[DVec2; 3]], y: f64) -> Vec<(f64, f64)> {
    let mut found: Vec<(f64, f64)> = triangles
        .iter()
        .filter_map(|triangle| extent(*triangle, y))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut joined: Vec<(f64, f64)> = Vec::with_capacity(found.len());
    for (left, right) in found {
        match joined.last_mut() {
            Some(last) if left <= last.1 + MEET => last.1 = last.1.max(right),
            _ => joined.push((left, right)),
        }
    }
    joined
}

/// The pixels of an image of `size` whose centre a face holds, row after row from the top:
/// those whose centre is more than [`CENTRE_MARGIN`] inside the face, across and down.
/// `triangles` are those of the face on the image, in pixels.
fn held(triangles: &[[DVec2; 3]], size: [u32; 2]) -> Vec<Row> {
    let triangles: Vec<[DVec2; 3]> = triangles
        .iter()
        .copied()
        .filter(|[a, b, c]| (*b - *a).perp_dot(*c - *a).abs() > NO_AREA)
        .collect();
    let ys = || triangles.iter().flatten().map(|corner| corner.y);
    let (top, bottom) = (
        ys().fold(f64::INFINITY, f64::min),
        ys().fold(f64::NEG_INFINITY, f64::max),
    );
    // The rows and the columns whose centres lie more than the margin inside a range, cut to
    // the image; the casts keep a number too large at the end of the range.
    let inside = |low: f64, high: f64, count: u32| {
        let first = (low + CENTRE_MARGIN - 0.5).ceil().max(0.);
        let last = (high - CENTRE_MARGIN - 0.5)
            .floor()
            .min(f64::from(count) - 1.);
        (first <= last).then_some((first as u32, last as u32))
    };
    let mut rows = Vec::new();
    let Some((first, last)) = inside(top, bottom, size[1]) else {
        return rows;
    };
    for y in first..=last {
        // The centre is held when the small square around it is: its top and its bottom sides
        // are inside the face, one stretch each.
        let centre = f64::from(y) + 0.5;
        let above = stretches(&triangles, centre - CENTRE_MARGIN);
        let below = stretches(&triangles, centre + CENTRE_MARGIN);
        let (mut i, mut j) = (0, 0);
        while let (Some(a), Some(b)) = (above.get(i), below.get(j)) {
            if let Some((first, last)) = inside(a.0.max(b.0), a.1.min(b.1), size[0]) {
                rows.push(Row { y, first, last });
            }
            if a.1 < b.1 {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    rows
}

/// How many pixels two faces share, each given as rows from the top with each pixel once.
fn shared(a: &[Row], b: &[Row]) -> usize {
    let (mut i, mut j, mut count) = (0, 0, 0);
    while let (Some(one), Some(other)) = (a.get(i), b.get(j)) {
        if one.y != other.y {
            if one.y < other.y {
                i += 1;
            } else {
                j += 1;
            }
            continue;
        }
        let (first, last) = (one.first.max(other.first), one.last.min(other.last));
        if first <= last {
            count += (last - first + 1) as usize;
        }
        if one.last < other.last {
            i += 1;
        } else {
            j += 1;
        }
    }
    count
}

/// The pairs of faces of different islands that lie on one another on an image of
/// `image_size`: those with a pixel whose centre both hold, more than [`CENTRE_MARGIN`] inside
/// each. What the editor warns about, with the number of such pixels; a pair without one is
/// not listed. In the order of the piece.
///
/// Islands that only touch, along a line or at a corner, share no centre, whether the line
/// runs between pixels or across them: the atlas of a ready-made shape and the cells
/// [`crate::geometry::atlas::allocate`] gives new faces are never told. Faces of one island
/// are never a pair either, even folded onto one another.
///
/// The cost is one walk over the rows each face crosses, a walk down the image that compares
/// the bounds of each face with those of the faces on the same rows, and the rows of the pairs
/// whose bounds cross: milliseconds for thousands of faces laid out apart or as one island,
/// quick enough to run after each edit. Only faces piled on one another cost a comparison of
/// rows for every pair.
pub fn overlapping_faces(
    mesh: &EditableMesh,
    image_size: [u32; 2],
) -> Result<Vec<Overlap>, String> {
    pairs(mesh, image_size, false)
}

/// The pairs of faces of one island that lie on one another on an image of `image_size`, as
/// [`overlapping_faces`] finds those of different islands: with a pixel whose centre both hold.
/// [`overlapping_faces`] never tells them, and an island laid out without a face on another
/// has none: the check of an unfolding ([`super::unfold_layout`]), made on the pixels and
/// apart from the test it makes as it grows.
pub fn overlaps_within_islands(
    mesh: &EditableMesh,
    image_size: [u32; 2],
) -> Result<Vec<Overlap>, String> {
    pairs(mesh, image_size, true)
}

/// The pairs of faces that share pixels: of one island when `within`, of different islands
/// when not.
fn pairs(mesh: &EditableMesh, image_size: [u32; 2], within: bool) -> Result<Vec<Overlap>, String> {
    let islands = island_indices(mesh);
    struct Shown {
        face: usize,
        island: usize,
        /// The first and the last column and row: `[left, top, right, bottom]`.
        bounds: [u32; 4],
        rows: Vec<Row>,
    }
    let mut shown: Vec<Shown> = face_rows(mesh, image_size, |_| true)?
        .into_iter()
        .filter_map(|(face, rows)| {
            let left = rows.iter().map(|row| row.first).min()?;
            let right = rows.iter().map(|row| row.last).max()?;
            Some(Shown {
                face,
                island: islands[face],
                bounds: [left, rows[0].y, right, rows[rows.len() - 1].y],
                rows,
            })
        })
        .collect();
    // From the top of the image down, each face meets only those still open on its first row.
    shown.sort_by_key(|face| (face.bounds[1], face.face));
    let mut open: Vec<usize> = Vec::new();
    let mut found = Vec::new();
    for (index, face) in shown.iter().enumerate() {
        open.retain(|other| shown[*other].bounds[3] >= face.bounds[1]);
        for other in open.iter().map(|other| &shown[*other]) {
            if (other.island == face.island) != within
                || other.bounds[0] > face.bounds[2]
                || face.bounds[0] > other.bounds[2]
            {
                continue;
            }
            let pixels = shared(&other.rows, &face.rows);
            if pixels > 0 {
                found.push((other.face.min(face.face), other.face.max(face.face), pixels));
            }
        }
        open.push(index);
    }
    found.sort_unstable();
    let faces = &mesh.data().faces;
    Ok(found
        .into_iter()
        .map(|(first, second, pixels)| Overlap {
            faces: [faces[first].id, faces[second].id],
            pixels,
        })
        .collect())
}

/// The pixels each face of `mesh` holds on an image of `image_size` (see [`held`]), with the
/// index of the face in the piece, for the faces `keep` takes.
fn face_rows(
    mesh: &EditableMesh,
    image_size: [u32; 2],
    keep: impl Fn(usize) -> bool,
) -> Result<Vec<(usize, Vec<Row>)>, String> {
    let size = pixels(image_size)?;
    Ok(mesh
        .data()
        .faces
        .iter()
        .zip(face_triangles(mesh))
        .enumerate()
        .filter(|(face, _)| keep(*face))
        .map(|(face, (shape, triangles))| {
            let triangles: Vec<[DVec2; 3]> = triangles
                .iter()
                .map(|triangle| {
                    triangle
                        .corners
                        .map(|corner| pixel(&shape.corners[corner], size))
                })
                .collect();
            (face, held(&triangles, image_size))
        })
        .collect())
}

/// Which pixels of an image of `image_size` faces of two islands both hold, row after row from
/// the top: the pixels [`overlapping_faces`] counts, where painting one face paints the other.
pub fn overlap_pixels(mesh: &EditableMesh, image_size: [u32; 2]) -> Result<Vec<bool>, String> {
    let islands = island_indices(mesh);
    let width = image_size[0] as usize;
    let count = width * image_size[1] as usize;
    // The island holding each pixel first, plus one; 0 for none yet.
    let mut owner = vec![0usize; count];
    let mut shared = vec![false; count];
    for (face, rows) in face_rows(mesh, image_size, |_| true)? {
        let island = islands[face] + 1;
        for row in rows {
            let start = row.y as usize * width;
            for x in row.first..=row.last {
                let index = start + x as usize;
                match owner[index] {
                    0 => owner[index] = island,
                    first if first != island => shared[index] = true,
                    _ => {}
                }
            }
        }
    }
    Ok(shared)
}

/// Which pixels of an image of `image_size` the faces `faces` hold, row after row from the top.
/// An id that is not a face of the mesh holds none.
pub fn face_pixels(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
) -> Result<Vec<bool>, String> {
    let wanted: std::collections::HashSet<ComponentId> = faces.iter().copied().collect();
    let data = mesh.data();
    let width = image_size[0] as usize;
    let mut held = vec![false; width * image_size[1] as usize];
    for (_, rows) in face_rows(mesh, image_size, |face| {
        wanted.contains(&data.faces[face].id)
    })? {
        for row in rows {
            let start = row.y as usize * width;
            held[start + row.first as usize..=start + row.last as usize].fill(true);
        }
    }
    Ok(held)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Corner, MeshData};

    /// Two unit squares side by side on the floor, sharing the edge from (1, 0) to (1, 1),
    /// with the UVs `first` and `second` at their corners (in the order of each face).
    fn two_squares(first: [[f32; 2]; 4], second: [[f32; 2]; 4]) -> EditableMesh {
        let mut data = MeshData::default();
        let points = [
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [2., 0., 0.],
            [2., 1., 0.],
        ];
        let ids: Vec<u32> = points
            .iter()
            .map(|at| data.add_vertex((*at).into()).unwrap())
            .collect();
        for (vertices, uvs) in [([0, 1, 2, 3], first), ([1, 4, 5, 2], second)] {
            data.add_face(
                vertices
                    .iter()
                    .zip(uvs)
                    .map(|(at, uv)| Corner {
                        vertex: ids[*at],
                        uv,
                        normal: None,
                    })
                    .collect(),
            )
            .unwrap();
        }
        data.complete_edges().unwrap();
        EditableMesh::new(data).unwrap()
    }

    #[test]
    fn faces_of_one_island_on_one_another_are_told_apart_from_those_of_two() {
        let first = [[0., 0.], [0.5, 0.], [0.5, 0.5], [0., 0.5]];
        // Folded back over the first across the edge they share, whose UVs are the same on
        // both: one island, the second face on the left half of the first.
        let folded = two_squares(first, [[0.5, 0.], [0.25, 0.], [0.25, 0.5], [0.5, 0.5]]);
        let within = overlaps_within_islands(&folded, [8, 8]).unwrap();
        let faces: Vec<ComponentId> = folded.data().faces.iter().map(|face| face.id).collect();
        assert_eq!(within.len(), 1, "{within:?}");
        assert_eq!(within[0].faces, [faces[0], faces[1]]);
        // Columns 2 and 3 of rows 0 to 3.
        assert_eq!(within[0].pixels, 8);
        assert_eq!(overlapping_faces(&folded, [8, 8]).unwrap(), []);
        // The same spot with the shared edge parted on the image: two islands, one on the other.
        let apart = two_squares(first, [[0.375, 0.], [0.25, 0.], [0.25, 0.5], [0.375, 0.5]]);
        assert_eq!(overlaps_within_islands(&apart, [8, 8]).unwrap(), []);
        let across = overlapping_faces(&apart, [8, 8]).unwrap();
        assert_eq!(across.len(), 1, "{across:?}");
        assert_eq!(across[0].faces, [faces[0], faces[1]]);
        assert_eq!(across[0].pixels, 4);
        // Laid side by side, joined, they share no pixel.
        let flat = two_squares(first, [[0.5, 0.], [1., 0.], [1., 0.5], [0.5, 0.5]]);
        assert_eq!(overlaps_within_islands(&flat, [8, 8]).unwrap(), []);
        assert_eq!(overlapping_faces(&flat, [8, 8]).unwrap(), []);
    }

    fn row(y: u32, first: u32, last: u32) -> Row {
        Row { y, first, last }
    }

    #[test]
    fn shared_pixels_are_counted_row_by_row() {
        let a = [row(0, 0, 3), row(1, 0, 3), row(1, 6, 9), row(3, 2, 2)];
        let b = [row(1, 2, 7), row(2, 0, 9), row(3, 0, 5)];
        // Row 1: columns 2, 3, 6 and 7. Row 3: column 2.
        assert_eq!(shared(&a, &b), 5);
        assert_eq!(shared(&b, &a), 5);
        assert_eq!(shared(&a, &[]), 0);
        assert_eq!(shared(&a[..1], &b), 0);
    }

    /// The two triangles of the rectangle from `min` to `max`.
    fn rectangle(min: [f64; 2], max: [f64; 2]) -> [[DVec2; 3]; 2] {
        let corners = [
            DVec2::new(min[0], min[1]),
            DVec2::new(max[0], min[1]),
            DVec2::new(max[0], max[1]),
            DVec2::new(min[0], max[1]),
        ];
        [
            [corners[0], corners[1], corners[2]],
            [corners[0], corners[2], corners[3]],
        ]
    }

    #[test]
    fn a_face_holds_the_centres_inside_it_and_none_on_its_sides() {
        // On whole pixels: every pixel of the rectangle, the ones its diagonal crosses too.
        let whole = held(&rectangle([2., 1.], [6., 4.]), [8, 8]);
        assert_eq!(whole, [row(1, 2, 5), row(2, 2, 5), row(3, 2, 5)]);
        // Sides through the centres of pixels hold none of those: a third of a pixel more or
        // less makes no difference to which centres are inside.
        let through = held(&rectangle([2.5, 1.5], [5.5, 3.5]), [8, 8]);
        assert_eq!(through, [row(2, 3, 4)]);
        let between = held(&rectangle([2.33, 1.33], [5.67, 3.67]), [8, 8]);
        assert_eq!(between, [row(1, 2, 5), row(2, 2, 5), row(3, 2, 5)]);
        // Two rectangles that share a side through centres: neither holds that column.
        let left = held(&rectangle([0., 0.], [3.5, 2.]), [8, 8]);
        let right = held(&rectangle([3.5, 0.], [8., 2.]), [8, 8]);
        assert_eq!(left, [row(0, 0, 2), row(1, 0, 2)]);
        assert_eq!(right, [row(0, 4, 7), row(1, 4, 7)]);
        assert_eq!(shared(&left, &right), 0);
        // Past the image only the pixels of the image count, and a line holds nothing.
        let past = held(&rectangle([-3., -3.], [2., 20.]), [8, 8]);
        assert_eq!(past.len(), 8);
        assert!(past.iter().all(|at| (at.first, at.last) == (0, 1)));
        assert!(held(&rectangle([9., 0.], [12., 4.]), [8, 8]).is_empty());
        assert!(held(&rectangle([1., 2.], [6., 2.]), [8, 8]).is_empty());
        // A triangle: the centres under its slanted side.
        let triangle = [[DVec2::new(0., 0.), DVec2::new(4., 0.), DVec2::new(0., 4.)]];
        assert_eq!(
            held(&triangle, [8, 8]),
            [row(0, 0, 2), row(1, 0, 1), row(2, 0, 0)]
        );
    }
}
