//! Islands that lie on one another, told as groups and taken apart.
use super::{
    islands::{Island, island_indices, islands},
    overlap::{Overlap, overlapping_faces},
    pixel, pixels, replaced,
};
use crate::{
    geometry::{EditableMesh, atlas},
    painting::mask::face_runs,
};
use glam::DVec2;
use std::collections::HashSet;

/// How far past a whole pixel, in pixels, the bounds of an island may reach and still not take
/// the next one: the rounding of a UV meant to sit on a line between pixels, and less than what
/// makes a face hold a centre ([`super::overlap::CENTRE_MARGIN`]).
const PIXEL_ROUNDING: f64 = 1e-4;

const NO_OVERLAP: &str = "Nenhuma ilha ocupa os mesmos pixels de outra.";
const NO_ROOM: &str = "Não há espaço livre na textura para separar as ilhas. Aumente o tamanho \
    da textura ou mova as ilhas à mão.";

/// The islands that lie on one another, in groups: two islands are in one group when faces of
/// theirs are a pair of `overlaps` ([`overlapping_faces`] of the same piece), or when a third
/// island lies on both. The groups come in the order of their first island in the piece, and so
/// do the islands of each; an island that lies on no other is in none.
pub fn overlap_groups(mesh: &EditableMesh, overlaps: &[Overlap]) -> Vec<Vec<Island>> {
    let of = island_indices(mesh);
    let all = islands(mesh);
    let prepared = mesh.prepared();
    let mut parent: Vec<usize> = (0..all.len()).collect();
    fn root(parent: &mut [usize], mut island: usize) -> usize {
        while parent[island] != island {
            parent[island] = parent[parent[island]];
            island = parent[island];
        }
        island
    }
    let mut told = vec![false; all.len()];
    for overlap in overlaps {
        let [Some(a), Some(b)] = overlap
            .faces
            .map(|face| prepared.faces.get(&face).map(|place| of[*place]))
        else {
            continue;
        };
        told[a] = true;
        told[b] = true;
        let (a, b) = (root(&mut parent, a), root(&mut parent, b));
        // The first island of a group in the order of the piece stands for it.
        parent[a.max(b)] = a.min(b);
    }
    let mut number = vec![usize::MAX; all.len()];
    let mut groups: Vec<Vec<Island>> = Vec::new();
    for (index, island) in all.into_iter().enumerate() {
        if !told[index] {
            continue;
        }
        let first = root(&mut parent, index);
        if number[first] == usize::MAX {
            number[first] = groups.len();
            groups.push(Vec::new());
        }
        groups[number[first]].push(island);
    }
    groups
}

/// Takes apart the islands that lie on one another on an image of `image_size`
/// ([`overlap_groups`]): the first island of each group stays where it is, and each of the
/// others moves, whole and by whole pixels, to room no face shows. An island keeps its shape,
/// its size and its place within the pixels, so its painting can go along pixel for pixel
/// ([`crate::painting::uv_move::move_pixels`]).
///
/// The room is found by [`atlas::place`] for the rectangle of whole pixels around each island:
/// clear of the pixels the faces that stay show, of the other islands that move and of
/// [`atlas::SHEET_GUTTER`] pixels around both. Refused when no island lies on another, and when
/// one of them has no room; nothing changes then.
pub fn separate_overlaps(
    mesh: &EditableMesh,
    image_size: [u32; 2],
) -> Result<EditableMesh, String> {
    let size = pixels(image_size)?;
    let overlaps = overlapping_faces(mesh, image_size)?;
    let groups = overlap_groups(mesh, &overlaps);
    let moving: Vec<&Island> = groups.iter().flat_map(|group| &group[1..]).collect();
    if moving.is_empty() {
        return Err(NO_OVERLAP.into());
    }
    let leaving: HashSet<_> = moving
        .iter()
        .flat_map(|island| island.faces.iter().copied())
        .collect();
    let width = image_size[0] as usize;
    let mut taken = vec![false; width * image_size[1] as usize];
    for (face, runs) in face_runs(mesh, image_size)? {
        if !leaving.contains(&face) {
            for run in runs {
                let row = run.y as usize * width;
                taken[row + run.first as usize..=row + run.last as usize].fill(true);
            }
        }
    }
    // The corner of the whole pixels around each island, and how many of them it takes.
    let around: Vec<(DVec2, [u32; 2])> = moving
        .iter()
        .map(|island| {
            let low = (island.bounds.min.as_dvec2() * size + PIXEL_ROUNDING).floor();
            let high = (island.bounds.max.as_dvec2() * size - PIXEL_ROUNDING)
                .ceil()
                .max(low + 1.);
            let cells = high - low;
            // An island larger than any image asks for more than fits: no room.
            let side = |cells: f64| cells.min(f64::from(u32::MAX)) as u32;
            (low, [side(cells.x), side(cells.y)])
        })
        .collect();
    let cells: Vec<[u32; 2]> = around.iter().map(|(_, cells)| *cells).collect();
    let places = atlas::place(image_size, &taken, &cells, atlas::SHEET_GUTTER).ok_or(NO_ROOM)?;
    let prepared = mesh.prepared();
    let faces = &mesh.data().faces;
    let mut moved = Vec::new();
    for ((island, (low, _)), place) in moving.iter().zip(&around).zip(&places) {
        let by = DVec2::new(f64::from(place[0]), f64::from(place[1])) - *low;
        for id in &island.faces {
            let face = *prepared.faces.get(id).expect("A face of an island");
            for (corner, at) in faces[face].corners.iter().enumerate() {
                moved.push((face, corner, pixel(at, size) + by));
            }
        }
    }
    replaced(mesh, size, &moved)
}
