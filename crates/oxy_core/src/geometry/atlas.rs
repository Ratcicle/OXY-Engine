//! Conservative island packing. Occupied face rectangles are never reused implicitly.
use super::{ComponentId, EditableMesh, operations::project_polygon};
use glam::{Vec2, Vec3};
use std::collections::HashSet;
pub struct Allocation {
    pub mesh: EditableMesh,
    pub expansion: u32,
}
/// `expansion` is explicit permission: 1 preserves old UVs, 2 doubles both PNG dimensions.
/// Existing pixels must be copied at (0,0), unchanged, by the caller when expanding a texture.
pub fn allocate(
    mesh: &EditableMesh,
    new_faces: &[ComponentId],
    size: [u32; 2],
    expansion: u32,
) -> Result<Allocation, String> {
    if new_faces.is_empty() {
        return Ok(Allocation {
            mesh: mesh.clone(),
            expansion: 1,
        });
    }
    if size.iter().any(|n| n.saturating_mul(expansion) < 8) {
        return Err(
            "As novas ilhas precisam de uma imagem com pelo menos 8 pixels em cada dimensão."
                .into(),
        );
    }
    if !matches!(expansion, 1 | 2)
        || size.contains(&0)
        || size.iter().any(|n| n.saturating_mul(expansion) > 8192)
    {
        return Err("O atlas ampliado excederia o limite de 8192 pixels. Cancele ou use menos superfícies novas.".into());
    }
    let ids = new_faces.iter().copied().collect::<HashSet<_>>();
    let columns = (size[0] * expansion / 16).clamp(1, 64) as usize;
    let rows = (size[1] * expansion / 16).clamp(1, 64) as usize;
    let mut occupied = vec![false; columns * rows];
    let factor = 1. / expansion as f32;
    for face in &mesh.data().faces {
        if !ids.contains(&face.id) {
            let min = face
                .corners
                .iter()
                .map(|c| Vec2::from(c.uv) * factor)
                .fold(Vec2::splat(f32::INFINITY), Vec2::min);
            let max = face
                .corners
                .iter()
                .map(|c| Vec2::from(c.uv) * factor)
                .fold(Vec2::splat(f32::NEG_INFINITY), Vec2::max);
            if min.min_element() < 0. || max.max_element() > 1. {
                return Err("O mapeamento usa repetição fora da imagem. Preserve a textura e organize esse atlas antes de adicionar ilhas.".into());
            }
            // Include a one-pixel gutter to protect bilinear sampling at existing seams.
            let start = (min
                - Vec2::new(
                    1. / (size[0] * expansion) as f32,
                    1. / (size[1] * expansion) as f32,
                ))
            .max(Vec2::ZERO);
            let end = (max
                + Vec2::new(
                    1. / (size[0] * expansion) as f32,
                    1. / (size[1] * expansion) as f32,
                ))
            .min(Vec2::ONE);
            for y in (start.y * rows as f32).floor() as usize
                ..((end.y * rows as f32).ceil() as usize).min(rows)
            {
                for x in (start.x * columns as f32).floor() as usize
                    ..((end.x * columns as f32).ceil() as usize).min(columns)
                {
                    occupied[y * columns + x] = true;
                }
            }
        }
    }
    let free = occupied
        .iter()
        .enumerate()
        .filter_map(|(i, &v)| (!v).then_some(i))
        .take(new_faces.len())
        .collect::<Vec<_>>();
    if free.len() != new_faces.len() {
        return Err("Sem espaço livre no atlas para pintar as novas faces separadamente. Crie uma cópia ampliada da textura ou cancele.".into());
    }
    let mut data = mesh.data().clone();
    let mut slots = free.into_iter();
    for face in &mut data.faces {
        if ids.contains(&face.id) {
            let slot = slots.next().unwrap();
            let base = Vec2::new(
                (slot % columns) as f32 / columns as f32,
                (slot / columns) as f32 / rows as f32,
            );
            let cell = Vec2::new(1. / columns as f32, 1. / rows as f32);
            let inset = Vec2::new(
                2. / (size[0] * expansion) as f32,
                2. / (size[1] * expansion) as f32,
            );
            let points = face
                .corners
                .iter()
                .map(|c| mesh.position(c.vertex).unwrap())
                .collect::<Vec<Vec3>>();
            for (c, uv) in face.corners.iter_mut().zip(project_polygon(&points)?) {
                c.uv = (base + inset + uv * (cell - inset * 2.)).to_array();
            }
        } else if expansion != 1 {
            for c in &mut face.corners {
                c.uv = (Vec2::from(c.uv) * factor).to_array();
            }
        }
    }
    Ok(Allocation {
        mesh: EditableMesh::new(data)?,
        expansion,
    })
}

/// The largest side of an atlas, the same one [`allocate`] grows to.
pub const MAX_SIDE: u32 = 8192;
/// Pixels left between two images on a sheet: each one's border is repeated one pixel out.
pub const SHEET_GUTTER: u32 = 2;

/// Where whole images go on one shared image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub size: [u32; 2],
    /// The top-left corner of each image, in the order they were given.
    pub places: Vec<[u32; 2]>,
}

/// Places images of `sizes` on one sheet, whole and unchanged, with a gutter between them. The
/// first one stays at the corner, as [`allocate`] keeps existing pixels at (0,0); the others
/// go in rows beside and below it, the tallest first. The sheet is as large as the rows need,
/// about as wide as it is tall, and never past [`MAX_SIDE`].
pub fn sheet(sizes: &[[u32; 2]]) -> Result<Sheet, String> {
    let too_large = || {
        format!(
            "As pinturas juntas passariam do limite de {MAX_SIDE} pixels de uma textura. Una \
             menos peças de cada vez, ou use texturas menores nelas."
        )
    };
    let Some(&first) = sizes.first() else {
        return Err("Nenhuma imagem para juntar.".into());
    };
    if sizes.iter().flatten().any(|side| *side == 0) {
        return Err("Uma das texturas não tem pixels.".into());
    }
    if sizes.iter().flatten().any(|side| *side > MAX_SIDE) {
        return Err(too_large());
    }
    let area: u64 = sizes
        .iter()
        .map(|[width, height]| u64::from(width + SHEET_GUTTER) * u64::from(height + SHEET_GUTTER))
        .sum();
    let widest = sizes.iter().map(|size| size[0]).max().unwrap_or(first[0]);
    let across = widest.max((area as f64).sqrt().ceil() as u32);
    let mut order: Vec<usize> = (1..sizes.len()).collect();
    order.sort_by(|a, b| sizes[*b][1].cmp(&sizes[*a][1]).then(a.cmp(b)));
    let mut places = vec![[0, 0]; sizes.len()];
    let mut size = first;
    let (mut x, mut y, mut row) = (first[0] + SHEET_GUTTER, 0u32, first[1]);
    for index in order {
        let [width, height] = sizes[index];
        if x + width > across {
            y = y.saturating_add(row + SHEET_GUTTER);
            x = 0;
            row = 0;
        }
        places[index] = [x, y];
        row = row.max(height);
        size = [size[0].max(x + width), size[1].max(y.saturating_add(row))];
        x += width + SHEET_GUTTER;
        if size[1] > MAX_SIDE {
            return Err(too_large());
        }
    }
    if size[0] > MAX_SIDE {
        return Err(too_large());
    }
    Ok(Sheet { size, places })
}

/// Where rectangles of `sizes` pixels go on an image of `size` that already has `taken` pixels
/// (row after row from the top, as [`footprint`] lists them): each one whole, inside the image
/// and never closer than `gutter` pixels to a taken pixel or to another rectangle; the border of
/// the image needs no gutter. The tallest go first, as on a [`sheet`], each to the first free
/// place found row after row from the top-left corner. Answers the top-left corner of each, in
/// the order they were given, or nothing when one of them has no room.
///
/// It keeps three bytes for each pixel of the image while it runs, and each rectangle walks the
/// free stretches of the rows above its place: quick on an image with room, at worst the
/// pixels of the image times the height of the rectangle on one that is nearly full.
pub fn place(
    size: [u32; 2],
    taken: &[bool],
    sizes: &[[u32; 2]],
    gutter: u32,
) -> Option<Vec<[u32; 2]>> {
    let (width, height) = (size[0] as usize, size[1] as usize);
    // A stretch of free pixels is counted in 16 bits.
    if width == 0 || height == 0 || width > usize::from(u16::MAX) || taken.len() != width * height {
        return None;
    }
    let gutter = gutter as usize;
    // Every pixel within the gutter of a taken one, across and then down.
    let mut across = vec![false; taken.len()];
    for (index, _) in taken.iter().enumerate().filter(|(_, taken)| **taken) {
        let (x, row) = (index % width, index - index % width);
        across[row + x.saturating_sub(gutter)..=row + (x + gutter).min(width - 1)].fill(true);
    }
    let mut blocked = vec![false; taken.len()];
    for (index, _) in across.iter().enumerate().filter(|(_, taken)| **taken) {
        let (x, y) = (index % width, index / width);
        for row in y.saturating_sub(gutter)..=(y + gutter).min(height - 1) {
            blocked[row * width + x] = true;
        }
    }
    drop(across);
    // The free pixels from each one to the right, itself included, and the longest of each row.
    let mut free = vec![0u16; taken.len()];
    let mut widest = vec![0u16; height];
    let count = |blocked: &[bool], free: &mut [u16], widest: &mut [u16], y: usize| {
        let (mut run, mut most) = (0u16, 0u16);
        for x in (0..width).rev() {
            run = if blocked[y * width + x] { 0 } else { run + 1 };
            free[y * width + x] = run;
            most = most.max(run);
        }
        widest[y] = most;
    };
    for y in 0..height {
        count(&blocked, &mut free, &mut widest, y);
    }
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|a, b| {
        (sizes[*b][1], sizes[*b][0])
            .cmp(&(sizes[*a][1], sizes[*a][0]))
            .then(a.cmp(b))
    });
    let mut places = vec![[0, 0]; sizes.len()];
    // Where the last rectangle went: one of the same size has no room before it either.
    let mut last: Option<([u32; 2], usize, usize)> = None;
    for index in order {
        let (wide, tall) = (sizes[index][0] as usize, sizes[index][1] as usize);
        if wide == 0 || tall == 0 || wide > width || tall > height {
            return None;
        }
        let (mut x, mut y) = match last {
            Some((same, x, y)) if same == sizes[index] => (x, y),
            _ => (0, 0),
        };
        let (x, y) = loop {
            if y + tall > height {
                return None;
            }
            if usize::from(widest[y]) >= wide {
                let mut found = false;
                while x + wide <= width && !found {
                    // A row that ends short of the rectangle sends it past the pixel in the way.
                    match (y..y + tall)
                        .map(|row| usize::from(free[row * width + x]))
                        .find(|run| *run < wide)
                    {
                        Some(run) => x += run + 1,
                        None => found = true,
                    }
                }
                if found {
                    break (x, y);
                }
            }
            x = 0;
            y += 1;
        };
        places[index] = [x as u32, y as u32];
        last = Some((sizes[index], x, y));
        for row in y.saturating_sub(gutter)..(y + tall + gutter).min(height) {
            blocked[row * width + x.saturating_sub(gutter)
                ..row * width + (x + wide + gutter).min(width)]
                .fill(true);
            count(&blocked, &mut free, &mut widest, row);
        }
    }
    Some(places)
}

/// The pixels of an image of `size` that the faces of `mesh` show: those whose centre is inside
/// one of its triangles on the image. Row after row, from the top.
pub fn footprint(mesh: &EditableMesh, size: [u32; 2]) -> Vec<bool> {
    let [width, height] = size;
    let mut covered = vec![false; width as usize * height as usize];
    let scale = Vec2::new(width as f32, height as f32);
    for triangle in &mesh.prepared().triangles {
        let face = mesh.face(triangle.face).expect("Validated face");
        let [a, b, c] = triangle
            .corners
            .map(|i| Vec2::from(face.corners[i].uv) * scale);
        let turn = (b - a).perp_dot(c - a);
        if turn.abs() < 1e-12 {
            continue;
        }
        let min = a.min(b).min(c).floor().max(Vec2::ZERO);
        let max = a.max(b).max(c).ceil().min(scale);
        for y in min.y as u32..max.y as u32 {
            for x in min.x as u32..max.x as u32 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let u = (p - a).perp_dot(c - a) / turn;
                let v = (b - a).perp_dot(p - a) / turn;
                if u >= 0. && v >= 0. && u + v <= 1. {
                    covered[(y * width + x) as usize] = true;
                }
            }
        }
    }
    covered
}
