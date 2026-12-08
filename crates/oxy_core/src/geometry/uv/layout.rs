//! Automatic UVs: faces laid flat on the image at their real size, in the room that is free.
use super::{
    MIN_FACE_AREA, face_triangles, image_area, islands::same_places, pixel, pixels,
    project::chosen, replaced, unfold::unfold,
};
use crate::{
    geometry::{ComponentId, EditableMesh, Triangle, atlas},
    painting::mask::face_runs,
};
use glam::{DVec2, DVec3};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// How alike the directions two faces look in must be for them to lie on one plane: the cosine
/// of under a degree, the same that giving thickness uses to tell one plane from two.
pub(super) const SAME_PLANE: f64 = 0.9999;

/// How close to straight up or down a plane must look to be laid out as seen from above, with
/// the X of the piece across the image; any other is laid out upright, as seen from its front.
const LYING: f64 = 0.999;

/// How much the density shrinks at each try when the islands do not fit at the density aimed
/// at, and how many tries it gets: down to about a thousandth of that density.
const FIT_STEP: f64 = 0.9;
const FIT_TRIES: i32 = 64;

/// The real area, in square units of the piece, under which a face has no size to measure a
/// density by.
const NO_REAL_AREA: f64 = 1e-12;

/// How far past a whole pixel, in pixels, an island may end and still not need the next one:
/// the rounding of its size times the density.
const PIXEL_ROUNDING: f64 = 1e-6;

/// How many halvings narrow down the largest density that fits, between one that fits and
/// the one a tenth larger that did not: to under a twentieth of a percent.
const NARROWING: usize = 8;

/// How long the search for the largest density that fits may narrow it down, for a refusal to
/// offer or for [`unfold_layout_within`] to take: on a piece of thousands of faces and a large
/// image each try takes a while, and the answer is the largest density found to fit by then.
const NARROWING_TIME: Duration = Duration::from_millis(500);

/// How far, as a fraction of itself, a density measured on a piece ([`laid_density`]) may be
/// from the one its faces were laid out at: the rounding of their UVs, with room to spare.
const MEASURED: f64 = 1e-5;

/// How many times [`settled`] brings a density down, by two hundred-thousandths at most each.
const SETTLING: usize = 16;

/// A density as the refusals write it, with the decimal comma.
fn shown(density: f32) -> String {
    format!("{density}").replace('.', ",")
}

/// A piece with new UVs for some faces, and the density they were laid out at.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoLayout {
    pub mesh: EditableMesh,
    /// Pixels of the image for each unit of the piece.
    pub density: f32,
    /// The density aimed at: the one asked for or, without one, the median of the faces left
    /// out. Larger than `density` when the faces only fitted smaller than the rest of the
    /// piece; none when there was no other face to match.
    pub wanted: Option<f32>,
}

/// The real area of a face, in square units of the piece.
fn real_area(mesh: &EditableMesh, triangles: &[Triangle]) -> f64 {
    triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = mesh.triangle_points(triangle).map(|point| point.as_dvec3());
            (b - a).cross(c - a).length() * 0.5
        })
        .sum()
}

/// The texel density of each of `faces` on an image of `image_size`: how many pixels of the
/// image one unit of the piece takes, as the square root of the area on the image over the real
/// area. In the order of the piece; a face without area on the image or on the piece has none,
/// and is left out.
pub fn texel_densities(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
) -> Vec<(ComponentId, f64)> {
    densities_by(mesh, faces, image_size, |_, triangles| {
        real_area(mesh, triangles)
    })
}

/// [`texel_densities`] over the area each face has laid flat, as [`unfold_layout`] lays it: a
/// folded face on the plane it is closest to, where it is smaller than it is on the piece. So a
/// face laid out at a density measures that density, folded or not.
pub fn laid_densities(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
) -> Vec<(ComponentId, f64)> {
    let normals = &mesh.prepared().face_normals;
    densities_by(mesh, faces, image_size, |place, triangles| {
        let normal = normals[place].as_dvec3().normalize_or(DVec3::Y);
        let (across, up) = upright(normal);
        let corners = &mesh.data().faces[place].corners;
        image_area(triangles, |corner| {
            let vertex = mesh.position(corners[corner].vertex);
            let at = vertex.expect("Validated vertex").as_dvec3();
            DVec2::new(at.dot(across), at.dot(up))
        })
    })
}

/// The densities of `faces`, with `real` giving the area on the piece of the face at a place in
/// it, from its triangles.
fn densities_by(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
    real: impl Fn(usize, &[Triangle]) -> f64,
) -> Vec<(ComponentId, f64)> {
    let Ok(size) = pixels(image_size) else {
        return Vec::new();
    };
    let wanted: HashSet<ComponentId> = faces.iter().copied().collect();
    let triangles = face_triangles(mesh);
    mesh.data()
        .faces
        .iter()
        .enumerate()
        .filter(|(_, face)| wanted.contains(&face.id))
        .filter_map(|(index, face)| {
            let shown = image_area(triangles[index], |corner| {
                pixel(&face.corners[corner], size)
            });
            let real = real(index, triangles[index]);
            (shown >= MIN_FACE_AREA && real > NO_REAL_AREA)
                .then(|| (face.id, (shown / real).sqrt()))
        })
        .collect()
}

/// The texel density of `faces` together: of each one's ([`texel_densities`]) the median, so a
/// few odd ones do not pull it; with an even number, the mean of the two in the middle. None
/// when no face has a density.
pub fn texel_density(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
) -> Option<f32> {
    median(texel_densities(mesh, faces, image_size))
}

/// [`texel_density`] of faces laid flat: the median of their [`laid_densities`]. The same, to
/// rounding, where no face is folded.
pub fn laid_density(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
) -> Option<f32> {
    median(laid_densities(mesh, faces, image_size))
}

fn median(densities: Vec<(ComponentId, f64)>) -> Option<f32> {
    let mut densities: Vec<f64> = densities.into_iter().map(|(_, density)| density).collect();
    densities.sort_by(f64::total_cmp);
    let middle = densities.len() / 2;
    match densities.len() {
        0 => None,
        count if count % 2 == 1 => Some(densities[middle] as f32),
        _ => Some(((densities[middle - 1] + densities[middle]) * 0.5) as f32),
    }
}

/// Faces laid out together, as one island: a face, neighbours on one plane, or neighbours
/// unfolded about their edges.
pub(super) struct Group {
    /// The faces, as places in the piece, and each of their corners on the plane of the group,
    /// in units of the piece from the top-left corner of the group.
    pub(super) faces: Vec<(usize, Vec<DVec2>)>,
    /// How far the group goes across and down, in units of the piece.
    pub(super) extent: DVec2,
}

/// The directions across and up of a plane that looks along `normal`, as a face of it is laid
/// out upright: as seen from the front of the plane, across is level and up on the piece is up
/// on the image; a plane lying down is seen from above or from below, with the X of the piece
/// across.
pub(super) fn upright(normal: DVec3) -> (DVec3, DVec3) {
    let level = if normal.y.abs() > LYING {
        DVec3::X
    } else {
        DVec3::Y.cross(normal)
    };
    let across = (level - normal * normal.dot(level)).normalize_or(DVec3::X);
    let up = normal.cross(across);
    (across, up)
}

/// The groups `places` fall into, in the order of the first face of each: faces joined by
/// edges that lie on the plane of the first of them go together, and every other face goes
/// alone.
fn groups(mesh: &EditableMesh, places: &[usize]) -> Vec<Group> {
    let prepared = mesh.prepared();
    let data = mesh.data();
    let mut position = vec![usize::MAX; data.faces.len()];
    for (index, face) in places.iter().enumerate() {
        position[*face] = index;
    }
    // A folded face has no plane of its own to share.
    let flat = |face: usize| !prepared.folded.contains(&data.faces[face].id);
    let mut beside: Vec<Vec<usize>> = vec![Vec::new(); places.len()];
    for uses in &prepared.incident_faces {
        let &[(first, _), (second, _)] = uses.as_slice() else {
            continue;
        };
        let (a, b) = (position[first], position[second]);
        if a != usize::MAX && b != usize::MAX && flat(first) && flat(second) {
            beside[a].push(b);
            beside[b].push(a);
        }
    }
    // Each group grows from its first face, and every face of it looks the way that one does:
    // faces that turn a little at each edge, as around a cylinder, do not add up to one plane.
    let mut grouped = vec![false; places.len()];
    let mut members: Vec<Vec<usize>> = Vec::new();
    for first in 0..places.len() {
        if grouped[first] {
            continue;
        }
        grouped[first] = true;
        let looks = prepared.face_normals[places[first]];
        let mut group = vec![first];
        let mut next = 0;
        while let Some(&at) = group.get(next) {
            next += 1;
            for &other in &beside[at] {
                let alike = f64::from(looks.dot(prepared.face_normals[places[other]]));
                if !grouped[other] && alike > SAME_PLANE {
                    grouped[other] = true;
                    group.push(other);
                }
            }
        }
        group.sort_unstable();
        members.push(group.into_iter().map(|at| places[at]).collect());
    }
    members
        .into_iter()
        .map(|faces| {
            let normal = faces
                .iter()
                .map(|face| prepared.face_normals[*face].as_dvec3())
                .sum::<DVec3>()
                .normalize_or(DVec3::Y);
            let (across, up) = upright(normal);
            let mut laid: Vec<(usize, Vec<DVec2>)> = faces
                .into_iter()
                .map(|face| {
                    let corners = data.faces[face]
                        .corners
                        .iter()
                        .map(|corner| {
                            let at = mesh
                                .position(corner.vertex)
                                .expect("Validated vertex")
                                .as_dvec3();
                            DVec2::new(at.dot(across), -at.dot(up))
                        })
                        .collect();
                    (face, corners)
                })
                .collect();
            let (min, max) = laid
                .iter()
                .flat_map(|(_, corners)| corners)
                .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(min, max), at| {
                    (min.min(*at), max.max(*at))
                });
            for at in laid.iter_mut().flat_map(|(_, corners)| corners) {
                *at -= min;
            }
            Group {
                faces: laid,
                extent: max - min,
            }
        })
        .collect()
}

/// The whole pixels each group needs at `density`, or nothing when one is larger than the image.
fn cells(groups: &[Group], density: f64, image_size: [u32; 2]) -> Option<Vec<[u32; 2]>> {
    groups
        .iter()
        .map(|group| {
            // A group that ends a hair past a pixel does not take the next one.
            let need = (group.extent * density - PIXEL_ROUNDING)
                .ceil()
                .max(DVec2::ONE);
            (need.x <= f64::from(image_size[0]) && need.y <= f64::from(image_size[1]))
                .then_some([need.x as u32, need.y as u32])
        })
        .collect()
}

/// Gives `faces` new UVs, flat and at their real size. Faces joined by edges that lie on one
/// plane (each looking, within under a degree, the way the first of them does) are laid out
/// together, joined, as one island; every other face is an island of its own, and a face that
/// bends is laid on the plane it is closest to. Each island keeps on the image the shape it
/// has on the piece, at `density` pixels of an image of `image_size` for each unit of the
/// piece, upright: a wall with its top to the top of the image, a floor as seen from above.
///
/// With a `density`, the islands take exactly that one, or the layout is refused. Without it
/// they take the median density of the faces left out ([`texel_density`]), so the new layout
/// matches the rest of the piece; where that does not fit, as on an atlas that is full, they
/// come out smaller: a tenth less at each try, until they fit. When no face is left out, or
/// none of them has area on the image, the tries start from the density that would fill every
/// free pixel. [`AutoLayout::wanted`] tells the density aimed at, for the caller to say when
/// the faces came out smaller than the rest.
///
/// The islands are placed by [`atlas::place`] on whole pixels: none crosses another nor the
/// pixels the faces left out show ([`crate::painting::mask`]), and [`atlas::SHEET_GUTTER`]
/// pixels stay free between them. The pixels `faces` show now are free to be used again.
/// Refused when there is no room at the density asked for, or at none of the densities tried,
/// down to islands of one pixel. The refusal of a density asked for tells what the islands ask
/// for there and offers the largest density that fits, found by more tries, narrowed for no
/// longer than [`NARROWING_TIME`].
///
/// The cost is that of [`atlas::place`] for each density tried that the free pixels could
/// hold: a fraction of a second for thousands of faces on an image of 1024 pixels, a few
/// seconds on one of 4096 when several densities are tried.
pub fn auto_layout(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
    density: Option<f32>,
) -> Result<AutoLayout, String> {
    lay_out(mesh, faces, image_size, Aim::asked(density), |places| {
        groups(mesh, places)
    })
    .map(|(layout, _)| layout)
}

/// The largest angle an unfolding takes, in degrees: faces folded flat onto one another.
pub const MAX_UNFOLD_ANGLE: f64 = 180.;

/// The angle an unfolding takes when none is asked for, in degrees, as the trial of real pieces
/// settled it: the walls of anything turned with 10 or more sides join (a ring of 16 bends
/// 22.5° per edge), while a 45° chamfer, the two-segment rounding of a box edge, stays a cut and
/// keeps boxes compact. At 40 a chamfered slide already unfolded around its front corner into
/// a slanted arm; the default 8-sided cylinder bends 45° and needs 45 or more.
pub const UNFOLD_ANGLE: f64 = 36.;

/// A piece unfolded by [`unfold_layout`].
#[derive(Clone, Debug, PartialEq)]
pub struct Unfolded {
    pub layout: AutoLayout,
    /// How many islands the faces came out in.
    pub islands: usize,
    /// How many edges two of the faces share that no seam keeps apart: those the unfolding
    /// could join along, at an angle large enough. None when every one of them is a seam.
    pub free_edges: usize,
}

/// Gives `faces` new UVs unfolded: faces stay flat and at their real size, and neighbours that
/// turn at their shared edge by `angle` degrees or less (from 0 to [`MAX_UNFOLD_ANGLE`]) are
/// turned about it onto the plane of their island, as paper is unfolded, as long as none lies
/// on another face of the island. With 0, only neighbours on one plane, within under a degree,
/// join. The edges in `seams` are never joined: no face joins an island through one, nor where
/// one would be a single line on the image. A face that does not lie on a plane (folded) is an
/// island of its own, laid on the plane it is closest to. Each island starts from its first face
/// in the order of the piece and takes first the neighbour that turns least (then the earlier
/// face, then the earlier edge); it is then turned so that its largest face (of equal ones, the
/// earlier) stands upright as [`auto_layout`] lays a face, its sides on rows and columns of
/// pixels. The same piece always gives the same UVs, to the bit, whatever order `faces` names
/// them in, though another order of the faces in the piece may give other islands. Where every
/// face is alone (no two turn by `angle` or less), the UVs are those of [`auto_layout`].
///
/// The cost is about linear in the faces: under a second for the 200,000 faces a piece may
/// have, as a tube, besides the layout on the image.
///
/// The islands are then laid out as [`auto_layout`] lays its own: at `density`, or without one
/// at the density of the faces left out or the largest that fits, upright, on whole pixels, in
/// the free room, with the same refusals. Refused too when the angle is out of its range or a
/// seam is not an edge of the piece.
pub fn unfold_layout(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
    density: Option<f32>,
    angle: f64,
    seams: &[ComponentId],
) -> Result<Unfolded, String> {
    unfold_at(mesh, faces, image_size, Aim::asked(density), angle, seams)
}

/// [`unfold_layout`] at `most` pixels per unit of the piece or, when the islands do not fit at
/// it, at the largest density below it that fits; never above it, nor at the density of the
/// faces left out. For faces that keep the size they have: `most` is their [`laid_density`].
///
/// Where they fit, the UVs are those [`unfold_layout`] gives for that density, to the bit. The
/// one exception is the rounding of a measured density: one that ends an island under two
/// hundred-thousandths of its length past a whole pixel is brought down to end it on the pixel,
/// so faces laid out here ask for the same pixels, and go back to the same places, when they
/// are measured and laid out again.
///
/// Where they do not, the density is narrowed down as the one a refusal of [`unfold_layout`]
/// offers, to under a twentieth of a percent (and for no longer than [`NARROWING_TIME`]), then
/// brought down in the same way, and [`AutoLayout::wanted`], `most`, is larger than
/// [`AutoLayout::density`]. Refused only when no density fits, besides what [`unfold_layout`]
/// refuses of the angle and the seams.
pub fn unfold_layout_within(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
    most: f32,
    angle: f64,
    seams: &[ComponentId],
) -> Result<Unfolded, String> {
    unfold_at(mesh, faces, image_size, Aim::Within(most), angle, seams)
}

/// [`unfold_layout`] and [`unfold_layout_within`], which differ in the density they aim at.
fn unfold_at(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
    aim: Aim,
    angle: f64,
    seams: &[ComponentId],
) -> Result<Unfolded, String> {
    if !(angle.is_finite() && (0. ..=MAX_UNFOLD_ANGLE).contains(&angle)) {
        return Err("O ângulo do desdobrar precisa ser um número de 0 a 180 graus.".into());
    }
    let prepared = mesh.prepared();
    let mut kept = HashSet::new();
    for seam in seams {
        kept.insert(*prepared.edges.get(seam).ok_or(
            "Uma das arestas de costura não existe mais nesta peça. Selecione as arestas de novo.",
        )?);
    }
    let mut free_edges = 0;
    let (layout, islands) = lay_out(mesh, faces, image_size, aim, |places| {
        let unfolded = unfold(mesh, places, angle.to_radians(), &kept);
        free_edges = unfolded.free_edges;
        unfolded.groups
    })?;
    Ok(Unfolded {
        layout,
        islands,
        free_edges,
    })
}

/// The density a layout aims at, in pixels of the image for each unit of the piece.
#[derive(Clone, Copy)]
enum Aim {
    /// That of the faces left out, or smaller until the islands fit.
    Rest,
    /// Exactly this one, or the layout is refused.
    Exact(f32),
    /// This one or, when the islands do not fit at it, the largest below it that fits.
    Within(f32),
}
impl Aim {
    /// What a command asks for: a density, or none.
    fn asked(density: Option<f32>) -> Self {
        density.map_or(Self::Rest, Self::Exact)
    }
}

/// `density` without what would end an island of `groups` past a whole pixel by up to `within`
/// of its length, and take the next one: the largest density not above it that ends each such
/// island on the pixel.
fn unrounded(groups: &[Group], density: f64, within: f64) -> f64 {
    groups
        .iter()
        .flat_map(|group| group.extent.to_array())
        .filter_map(|extent| {
            let length = extent * density;
            let whole = length.floor();
            let past = length - whole;
            (whole >= 1. && past > PIXEL_ROUNDING && past <= length * within)
                .then(|| whole / extent)
        })
        .fold(density, f64::min)
}

/// `density`, brought down until no island of `groups` ends past a whole pixel by so little that
/// the density, measured later on the piece, could ask for another number of pixels: by twice
/// [`MEASURED`] or less. As it is when there are so many islands that one always does.
fn settled(groups: &[Group], density: f64) -> f64 {
    let mut at = density;
    for _ in 0..SETTLING {
        let next = unrounded(groups, at, MEASURED * 2.);
        if next == at {
            return at;
        }
        at = next;
    }
    density
}

/// Lays out on the image the islands `group` makes of the places of `faces` in the piece, as
/// [`auto_layout`] tells: at one density, on whole pixels, in the free room. With the number
/// of islands.
fn lay_out(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image_size: [u32; 2],
    aim: Aim,
    group: impl FnOnce(&[usize]) -> Vec<Group>,
) -> Result<(AutoLayout, usize), String> {
    let size = pixels(image_size)?;
    let places = chosen(mesh, faces)?;
    if let Aim::Exact(density) | Aim::Within(density) = aim
        && !(density.is_finite() && density > 0.)
    {
        return Err(
            "A densidade precisa ser um número maior que zero, em pixels por unidade da peça."
                .into(),
        );
    }
    let data = mesh.data();
    let laid_out: HashSet<ComponentId> = places.iter().map(|face| data.faces[*face].id).collect();
    let width = image_size[0] as usize;
    let mut taken = vec![false; width * image_size[1] as usize];
    for (face, runs) in face_runs(mesh, image_size)? {
        if !laid_out.contains(&face) {
            for run in runs {
                let row = run.y as usize * width;
                taken[row + run.first as usize..=row + run.last as usize].fill(true);
            }
        }
    }
    let groups = group(&places);
    let free = taken.iter().filter(|taken| !**taken).count() as u64;
    let place = |density: f64| {
        let cells = cells(&groups, density, image_size)?;
        // More pixels than there are free never fit: not worth looking for their places.
        let needed: u64 = cells
            .iter()
            .map(|[wide, tall]| u64::from(*wide) * u64::from(*tall))
            .sum();
        if needed > free {
            return None;
        }
        atlas::place(image_size, &taken, &cells, atlas::SHEET_GUTTER)
    };
    // `from` and then smaller and smaller densities, until one fits.
    let fit = |from: f64| {
        let mut density = from;
        for _ in 0..FIT_TRIES {
            if let Some(corners) = place(density) {
                return Some((density, corners));
            }
            // With every island down to one pixel, a smaller density asks for the same room.
            if groups
                .iter()
                .all(|group| (group.extent * density).max_element() <= 1.)
            {
                break;
            }
            density *= FIT_STEP;
        }
        None
    };
    let rest: Vec<ComponentId> = data
        .faces
        .iter()
        .map(|face| face.id)
        .filter(|face| !laid_out.contains(face))
        .collect();
    // The density that would fill every free pixel: above it, the islands ask for more pixels
    // than there are free, and never fit.
    let area: f64 = groups
        .iter()
        .map(|group| group.extent.x * group.extent.y)
        .sum();
    let fill = (free as f64 / area.max(NO_REAL_AREA)).sqrt();
    let laid = |density: f64, corners: &[[u32; 2]]| {
        let moved: Vec<(usize, usize, DVec2)> = groups
            .iter()
            .zip(corners)
            .flat_map(|(group, corner)| {
                let origin = DVec2::new(f64::from(corner[0]), f64::from(corner[1]));
                group.faces.iter().flat_map(move |(face, laid)| {
                    laid.iter()
                        .enumerate()
                        .map(move |(index, at)| (*face, index, origin + *at * density))
                })
            })
            .collect();
        replaced(mesh, size, &moved)
    };
    // A density that fits, settled. In the rare case the smaller islands find no room, as it is.
    let settle = |(density, corners)| {
        let lower = settled(&groups, density);
        if lower < density
            && let Some(corners) = place(lower)
        {
            return (lower, corners);
        }
        (density, corners)
    };
    let (wanted, found) = match aim {
        Aim::Exact(density) => {
            let exact = f64::from(density);
            (Some(density), place(exact).map(|corners| (exact, corners)))
        }
        Aim::Within(most) => {
            let today = unrounded(&groups, f64::from(most), MEASURED);
            match place(today) {
                Some(corners) => {
                    // Faces already where this puts them stay there, without settling again.
                    let stay = settled(&groups, today) == today
                        || laid(today, &corners).is_ok_and(|after| same_places(mesh, &after));
                    let found = if stay {
                        (today, corners)
                    } else {
                        settle((today, corners))
                    };
                    (Some(found.0 as f32), Some(found))
                }
                None => {
                    let below = largest_below(&place, &fit, today, fill);
                    (Some(most), below.map(settle))
                }
            }
        }
        Aim::Rest => match texel_density(mesh, &rest, image_size) {
            Some(around) => (Some(around), fit(f64::from(around))),
            None => (None, fit(fill)),
        },
    };
    let Some((density, corners)) = found else {
        let [wide, tall] = image_size;
        let one = groups.len() == 1;
        let they = if one { "Ela cabe" } else { "Elas cabem" };
        let Aim::Exact(asked) = aim else {
            let islands = if one {
                "nem reduzida, a ilha cabe".to_owned()
            } else {
                format!("nem reduzidas, as {} ilhas cabem", groups.len())
            };
            return Err(format!(
                "Não há espaço livre na textura para essas faces: {islands} nos {free} pixels \
                 livres da textura de {wide} × {tall}. Aumente o tamanho da textura ou escolha \
                 menos faces."
            ));
        };
        // What the islands ask for at that density, the image aside.
        let need: Vec<DVec2> = groups
            .iter()
            .map(|group| {
                (group.extent * f64::from(asked) - PIXEL_ROUNDING)
                    .ceil()
                    .max(DVec2::ONE)
            })
            .collect();
        let side = DVec2::new(f64::from(wide), f64::from(tall));
        // The island that passes the sides of the image the most, when one does: then the
        // pixels of all of them tell nothing more, and may be more than a number holds.
        let past = need
            .iter()
            .copied()
            .filter(|need| need.x > side.x || need.y > side.y)
            .max_by(|a, b| {
                (*a / side)
                    .max_element()
                    .total_cmp(&(*b / side).max_element())
            });
        let asked_for = if let Some(past) = past {
            let island = if one {
                "a ilha pede".to_owned()
            } else {
                format!("uma das {} ilhas pede", groups.len())
            };
            format!(
                "{island} {:.0} × {:.0} pixels, mais que a textura de {wide} × {tall}",
                past.x, past.y
            )
        } else {
            // Each island fits in the image, so its pixels are a number the image holds.
            let need: Vec<[u64; 2]> = need
                .iter()
                .map(|need| [need.x as u64, need.y as u64])
                .collect();
            let total = need.iter().map(|[w, h]| w * h).fold(0, u64::saturating_add);
            let [largest_w, largest_h] = need
                .iter()
                .copied()
                .max_by_key(|[w, h]| w * h)
                .unwrap_or([0, 0]);
            // The gutter is not counted: it depends on where each island goes.
            let gutter = atlas::SHEET_GUTTER;
            let islands = if one {
                format!(
                    "a ilha pede {total} pixels ({largest_w} × {largest_h}), sem contar os \
                     {gutter} pixels de folga em volta dela"
                )
            } else {
                format!(
                    "as {} ilhas pedem {total} pixels (a maior, {largest_w} × {largest_h}), sem \
                     contar os {gutter} pixels de folga em volta de cada uma",
                    groups.len()
                )
            };
            format!("{islands}, e a textura de {wide} × {tall} tem {free} pixels livres")
        };
        let advice = match fits_below(&place, &fit, f64::from(asked), fill) {
            Some(fits) => format!(
                "{they} a {} pixels por unidade; use essa densidade, aumente o tamanho da \
                 textura ou escolha menos faces.",
                shown(fits)
            ),
            None => "Nenhuma densidade menor cabe; aumente o tamanho da textura ou escolha \
                 menos faces."
                .to_owned(),
        };
        return Err(format!(
            "Não há espaço livre na textura para essas faces a {} pixels por unidade: \
             {asked_for}. {advice}",
            shown(asked)
        ));
    };
    Ok((
        AutoLayout {
            mesh: laid(density, &corners)?,
            density: density as f32,
            wanted,
        },
        groups.len(),
    ))
}

/// A density under `asked` at which the islands fit, with their places there, and one above it
/// at which they do not. `fit` tries smaller and smaller densities from the one given, starting
/// no higher than `fill`, above which the islands ask for more pixels than are free; between
/// the one it found and the one a tenth larger, which did not fit, halvings narrow it down,
/// until `late` stops them.
fn narrowed<T>(
    place: &impl Fn(f64) -> Option<T>,
    fit: &impl Fn(f64) -> Option<(f64, T)>,
    asked: f64,
    fill: f64,
    late: &impl Fn() -> bool,
) -> Option<(f64, T, f64)> {
    let (mut low, mut places) = fit((asked * FIT_STEP).min(fill))?;
    let mut high = (low / FIT_STEP).min(asked);
    for _ in 0..NARROWING {
        if late() {
            break;
        }
        let middle = (low + high) * 0.5;
        match place(middle) {
            Some(found) => (low, places) = (middle, found),
            None => high = middle,
        }
    }
    Some((low, places, high))
}

/// The step a density is written in: whole pixels per unit from 10 up, hundredths below.
fn step(density: f64) -> f64 {
    if density >= 10. { 1. } else { 0.01 }
}

/// The largest density under `asked` at which the islands fit, as [`narrowed`] finds it, and
/// their places there. Past [`NARROWING_TIME`] it is the largest found to fit by then.
fn largest_below<T>(
    place: &impl Fn(f64) -> Option<T>,
    fit: &impl Fn(f64) -> Option<(f64, T)>,
    asked: f64,
    fill: f64,
) -> Option<(f64, T)> {
    let started = Instant::now();
    let late = || started.elapsed() > NARROWING_TIME;
    let (low, places, high) = narrowed(place, fit, asked, fill, &late)?;
    // The islands take whole pixels, so the largest density that fits often lies on a step.
    let step = step(low);
    let above = (low / step).ceil() * step;
    if above > low
        && above < high
        && !late()
        && let Some(there) = place(above)
    {
        return Some((above, there));
    }
    Some((low, places))
}

/// The largest density under `asked` at which the islands fit, as [`narrowed`] finds it, as a
/// number a command can give back: whole pixels per unit from 10 up, hundredths below, checked
/// to fit. Past [`NARROWING_TIME`] the narrowing stops, and the density offered is the largest
/// found to fit by then.
fn fits_below<T>(
    place: &impl Fn(f64) -> Option<T>,
    fit: &impl Fn(f64) -> Option<(f64, T)>,
    asked: f64,
    fill: f64,
) -> Option<f32> {
    let started = Instant::now();
    let late = || started.elapsed() > NARROWING_TIME;
    let (low, _, _) = narrowed(place, fit, asked, fill, &late)?;
    let step = step(low);
    let written = |count: f64| (count * step) as f32;
    // The islands take whole pixels, so the largest density that fits often lies on a step:
    // the step just above where the halvings stopped first, then the ones below it.
    // Late, only the step just below.
    let mut count = if late() {
        (low / step).floor()
    } else {
        (low / step).ceil()
    };
    for _ in 0..4 {
        if count <= 0. {
            break;
        }
        let density = written(count);
        if place(f64::from(density)).is_some() {
            return Some(density);
        }
        if late() {
            break;
        }
        count = if count * step > low {
            (low / step).floor()
        } else {
            (count * 0.99).floor().min(count - 1.)
        };
    }
    // The density found to fit, as a number a command gives: the nearest one not above it.
    let mut written = low as f32;
    if f64::from(written) > low {
        written = f32::from_bits(written.to_bits() - 1);
    }
    Some(written).filter(|written| place(f64::from(*written)).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_needs_whole_pixels_and_at_least_one() {
        let group = |across: f64, down: f64| Group {
            faces: Vec::new(),
            extent: DVec2::new(across, down),
        };
        let groups = [group(1., 0.5), group(0.3, 0.01)];
        assert_eq!(cells(&groups, 16., [64, 64]), Some(vec![[16, 8], [5, 1]]));
        // 16 pixels and a rounding do not ask for 17.
        assert_eq!(
            cells(&groups[..1], 16.000_000_01, [64, 64]),
            Some(vec![[16, 8]])
        );
        assert_eq!(cells(&groups, 65., [64, 64]), None);
    }
}
