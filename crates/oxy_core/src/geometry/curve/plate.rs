//! Placa: a closed outline filled with a face on each side and walls between them.
use super::{
    super::{MAX_FACE_CORNERS, MeshData, primitives::Builder},
    Fill, MARGIN, MAX_RINGS, MAX_THICKNESS, Plate, SAME_POINT, Side, crossings, signed_area, size,
};
use glam::{DVec2, Vec2, Vec3};
use std::ops::Range;

pub(super) const OPEN: &str = "Feche o contorno para fazer uma placa: clique no primeiro ponto.";
pub(super) const TOO_FEW: &str = "A placa precisa de ao menos 3 pontos.";
pub(super) const CROSSED: &str = "O contorno cruza ou toca a si mesmo; mova ou tire um ponto.";
const NO_AREA: &str = "O contorno não tem área.";
const THICKNESS: &str = "A espessura vai de 0 a 100 m.";
const RINGS: &str = "Anéis vai de 1 a 8.";
const RINGS_CROSS: &str = "Os anéis se cruzariam neste contorno: do centro dele não se vê toda a borda. Use uma face só, sem anéis.";
/// Rows the wall strip may wrap into on the image.
const MAX_ROWS: usize = 48;

pub(super) fn check(plate: &Plate) -> Result<(), String> {
    if !plate.thickness.is_finite() || !(0. ..=MAX_THICKNESS).contains(&plate.thickness) {
        return Err(THICKNESS.into());
    }
    if let Fill::Rings { count } = plate.fill
        && !(1..=MAX_RINGS).contains(&count)
    {
        return Err(RINGS.into());
    }
    Ok(())
}

/// The plate of the closed `outline`, in curve space: the front cap faces +z, toward the
/// camera, whichever way the outline runs. `corners` marks the clicked corners, where smooth
/// walls break. For k samples and a thickness, one face a cap: 2k vertices, 3k edges and
/// k + 2 faces, closed.
pub fn plate(outline: &[Vec2], corners: &[bool], plate: &Plate) -> Result<MeshData, String> {
    check(plate)?;
    let k = outline.len();
    if k < 3 {
        return Err(TOO_FEW.into());
    }
    if k > MAX_FACE_CORNERS {
        return Err(format!(
            "O contorno teria {k} pontos, mais que os 512 de uma face; use menos segmentos por trecho."
        ));
    }
    if !crossings(outline, true).is_empty() {
        return Err(CROSSED.into());
    }
    let size = size(outline);
    let area = signed_area(outline);
    if area.abs() < (SAME_POINT * size).powi(2) {
        return Err(NO_AREA.into());
    }
    // Counter-clockwise as the camera sees it, still from the first point.
    let order: Vec<usize> = if area > 0. {
        (0..k).collect()
    } else {
        std::iter::once(0).chain((1..k).rev()).collect()
    };
    let rim: Vec<Vec2> = order.iter().map(|&i| outline[i]).collect();
    let corner: Vec<bool> = order
        .iter()
        .map(|&i| corners.get(i).copied().unwrap_or(false))
        .collect();
    let rings = rings(&rim, plate.fill, size)?;
    // Thinner than the tolerance, the walls would be edges of no length.
    let t = if plate.thickness < SAME_POINT * size {
        0.
    } else {
        plate.thickness
    };
    let (back, front) = match plate.side {
        Side::Back => (-t, 0.),
        Side::Center => (-t * 0.5, t * 0.5),
        Side::Front => (0., t),
    };
    let layout = Layout::new(&rim, t);
    let mut b = Builder::default();
    let level = |b: &mut Builder, z: f32| -> Result<Vec<Vec<u32>>, String> {
        rings
            .iter()
            .map(|ring| ring.iter().map(|p| b.vertex(p.extend(z))).collect())
            .collect()
    };
    let front_ids = level(&mut b, front)?;
    let back_ids = if t > 0. {
        Some(level(&mut b, back)?)
    } else {
        None
    };
    cap(
        &mut b,
        &rings,
        &front_ids,
        |p| layout.front(p),
        Vec3::Z,
        false,
    )?;
    if let Some(back_ids) = &back_ids {
        cap(
            &mut b,
            &rings,
            back_ids,
            |p| layout.back(p),
            Vec3::NEG_Z,
            true,
        )?;
        walls(
            &mut b,
            &rim,
            &corner,
            plate.smooth_walls,
            &front_ids[0],
            &back_ids[0],
            &layout,
        )?;
    }
    Ok(b.data)
}

/// The outline and its shrunk copies, outermost first. Each copy is the outline scaled toward
/// its centroid, so the quads between two of them only stay apart when the centroid sees the
/// whole border: it must lie on the inner side of every edge.
fn rings(rim: &[Vec2], fill: Fill, size: f32) -> Result<Vec<Vec<Vec2>>, String> {
    let Fill::Rings { count } = fill else {
        return Ok(vec![rim.to_vec()]);
    };
    let center = centroid(rim);
    let k = rim.len();
    // The smallest copy must still keep the centroid off its edges.
    let clearance = f64::from(SAME_POINT * size) * f64::from(count + 1);
    for i in 0..k {
        let (a, b) = (rim[i].as_dvec2(), rim[(i + 1) % k].as_dvec2());
        let along = b - a;
        if along.perp_dot(center - a) <= clearance * along.length() {
            return Err(RINGS_CROSS.into());
        }
    }
    Ok((0..=count)
        .map(|r| {
            let scale = 1. - f64::from(r) / f64::from(count + 1);
            rim.iter()
                .map(|p| (center + (p.as_dvec2() - center) * scale).as_vec2())
                .collect()
        })
        .collect())
}
/// The centroid of the area of the counter-clockwise `rim`.
fn centroid(rim: &[Vec2]) -> DVec2 {
    let origin = rim[0].as_dvec2();
    let (mut sum, mut twice) = (DVec2::ZERO, 0.);
    for (a, b) in rim.iter().zip(rim.iter().cycle().skip(1)) {
        let (a, b) = (a.as_dvec2() - origin, b.as_dvec2() - origin);
        let cross = a.perp_dot(b);
        sum += (a + b) * cross;
        twice += cross;
    }
    origin + sum / (3. * twice)
}
/// One cap: quads between the rings, then the innermost ring as one face. The back cap runs
/// the other way round.
fn cap(
    b: &mut Builder,
    rings: &[Vec<Vec2>],
    ids: &[Vec<u32>],
    uv: impl Fn(Vec2) -> Vec2,
    normal: Vec3,
    reverse: bool,
) -> Result<(), String> {
    let k = rings[0].len();
    let face = |b: &mut Builder, mut corners: Vec<(u32, Vec2)>| {
        if reverse {
            corners.reverse();
        }
        let (ids, points): (Vec<u32>, Vec<Vec2>) = corners.into_iter().unzip();
        let uvs: Vec<Vec2> = points.into_iter().map(&uv).collect();
        b.face(&ids, &uvs, &[normal])
    };
    for r in 0..rings.len() - 1 {
        for i in 0..k {
            let j = (i + 1) % k;
            face(
                b,
                vec![
                    (ids[r][i], rings[r][i]),
                    (ids[r][j], rings[r][j]),
                    (ids[r + 1][j], rings[r + 1][j]),
                    (ids[r + 1][i], rings[r + 1][i]),
                ],
            )?;
        }
    }
    let last = rings.len() - 1;
    face(b, (0..k).map(|i| (ids[last][i], rings[last][i])).collect())
}
/// The walls, each from the front edge down to the back one, facing out of the outline.
fn walls(
    b: &mut Builder,
    rim: &[Vec2],
    corner: &[bool],
    smooth: bool,
    front: &[u32],
    back: &[u32],
    layout: &Layout,
) -> Result<(), String> {
    let k = rim.len();
    // Counter-clockwise, the outside is on the right of each edge.
    let out: Vec<Vec3> = (0..k)
        .map(|i| {
            let along = rim[(i + 1) % k] - rim[i];
            Vec2::new(along.y, -along.x).normalize().extend(0.)
        })
        .collect();
    let at = |i: usize, wall: usize| {
        if !smooth || corner[i] {
            return out[wall];
        }
        (out[(i + k - 1) % k] + out[i])
            .try_normalize()
            .unwrap_or(out[wall])
    };
    for (row, walls) in layout.rows.iter().enumerate() {
        for i in walls.clone() {
            let j = (i + 1) % k;
            let [top, bottom] = layout.row_v(row);
            let [u0, u1] = layout.wall_u(walls, i);
            b.face(
                &[front[j], front[i], back[i], back[j]],
                &[
                    Vec2::new(u1, top),
                    Vec2::new(u0, top),
                    Vec2::new(u0, bottom),
                    Vec2::new(u1, bottom),
                ],
                &[at(j, i), at(i, i), at(i, i), at(j, i)],
            )?;
        }
    }
    Ok(())
}

/// Where the parts of a plate go on the image, all at one density so a brush paints alike on
/// a cap and on a wall: the two caps side by side on top, the back one mirrored so it reads
/// from behind, and the walls in rows below, the strip wrapping when it is long and thin.
struct Layout {
    /// Image units for each metre.
    density: f32,
    min: Vec2,
    max: Vec2,
    /// Where each wall starts along the outline, in metres, and the total at the end.
    along: Vec<f32>,
    /// The walls in each row of the strip.
    rows: Vec<Range<usize>>,
    thickness: f32,
}
impl Layout {
    fn new(rim: &[Vec2], thickness: f32) -> Self {
        let k = rim.len();
        let (min, max) = rim
            .iter()
            .fold((rim[0], rim[0]), |(min, max), p| (min.min(*p), max.max(*p)));
        let extent = max - min;
        let mut along = vec![0.];
        for i in 0..k {
            along.push(along[i] + rim[i].distance(rim[(i + 1) % k]));
        }
        let caps = |caps: f32| (1. - (caps + 1.) * MARGIN) / (caps * extent.x);
        if thickness <= 0. {
            return Self {
                density: caps(1.).min((1. - 2. * MARGIN) / extent.y),
                min,
                max,
                along,
                rows: Vec::new(),
                thickness,
            };
        }
        let mut best: Option<(f32, Vec<Range<usize>>)> = None;
        for count in 1..=k.min(MAX_ROWS) {
            let rows = split(&along, count);
            let longest = rows
                .iter()
                .map(|r| along[r.end] - along[r.start])
                .fold(0., f32::max);
            let height = (1. - (rows.len() as f32 + 2.) * MARGIN)
                / (extent.y + rows.len() as f32 * thickness);
            let density = caps(2.).min((1. - 2. * MARGIN) / longest).min(height);
            if best.as_ref().is_none_or(|(d, _)| density > *d) {
                best = Some((density, rows));
            }
        }
        let (density, rows) = best.expect("At least one row");
        Self {
            density,
            min,
            max,
            along,
            rows,
            thickness,
        }
    }
    fn front(&self, p: Vec2) -> Vec2 {
        Vec2::new(
            MARGIN + (p.x - self.min.x) * self.density,
            MARGIN + (self.max.y - p.y) * self.density,
        )
    }
    fn back(&self, p: Vec2) -> Vec2 {
        let left = 2. * MARGIN + (self.max.x - self.min.x) * self.density;
        Vec2::new(
            left + (self.max.x - p.x) * self.density,
            MARGIN + (self.max.y - p.y) * self.density,
        )
    }
    /// The top (front edge) and bottom (back edge) of a row of walls.
    fn row_v(&self, row: usize) -> [f32; 2] {
        let top = 2. * MARGIN
            + (self.max.y - self.min.y) * self.density
            + row as f32 * (self.thickness * self.density + MARGIN);
        [top, top + self.thickness * self.density]
    }
    fn wall_u(&self, row: &Range<usize>, wall: usize) -> [f32; 2] {
        let start = self.along[row.start];
        [wall, wall + 1].map(|i| MARGIN + (self.along[i] - start) * self.density)
    }
}
/// The walls cut into `count` rows of about the same length, at the edge ends nearest each
/// share; fewer when two cuts would fall on one place.
fn split(along: &[f32], count: usize) -> Vec<Range<usize>> {
    let k = along.len() - 1;
    let total = along[k];
    let mut cuts = vec![0];
    for share in 1..count {
        let target = total * share as f32 / count as f32;
        let nearest = (1..k)
            .min_by(|&a, &b| {
                (along[a] - target)
                    .abs()
                    .total_cmp(&(along[b] - target).abs())
            })
            .unwrap_or(k);
        if nearest > *cuts.last().unwrap() && nearest < k {
            cuts.push(nearest);
        }
    }
    cuts.push(k);
    cuts.windows(2).map(|w| w[0]..w[1]).collect()
}
