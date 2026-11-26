//! Proportional editing: a component Move, Rotate or Scale that also takes the vertices around
//! the selection, less and less towards the edge of a radius.
//!
//! The work is split by how often it changes. A [`Field`] holds the world positions and the
//! edges of a mesh, once per mesh revision and world matrix. [`weights`] gives every vertex its
//! share of the motion, once per gesture (and again when the reach changes). [`transform`] then
//! runs on every frame of the drag, as `edit::transform` does, and validates the same way.
//!
//! Distances are world metres, so the radius on screen means the same on a piece scaled 2x.
//! The weight uses the straight-line distance to the nearest selected vertex, optionally in a
//! view plane: a front vertex and its twin behind it then share their weight, and a move in
//! that plane keeps the walls between them flat. "Only the connected part" is a gate, not the
//! metric: a vertex counts only when an edge path from the selection reaches it within twice
//! the radius. Measuring along edges instead would give diamonds on a grid (a diagonal is up to
//! √2 longer along edges), while the gate still keeps a loose island and the far side of a
//! narrow waist still. The gate cuts sharply: a vertex just past it keeps still even when it is
//! close in a straight line, which is the point at a waist. In a view plane the gate measures
//! the edges as the view shows them too, so an edge seen end on (the wall between a front
//! vertex and its twin) costs nothing and the twins always move together. In a view that sees
//! a surface edge on, the vertices behind one another share a projected distance of 0, so the
//! gate is then the only edge of the motion and a large move can make the surface cross itself
//! (refused).
use super::{ComponentId, EditableMesh, selection::Selection};
use glam::{EulerRot, Mat4, Quat, Vec3};
use std::{borrow::Cow, cmp::Reverse, collections::BinaryHeap};

pub const MIN_RADIUS: f32 = 0.01;
pub const MAX_RADIUS: f32 = 100.0;
/// Smaller weights are dropped: they would move a vertex by less than a ten-thousandth.
pub const WEIGHT_FLOOR: f32 = 1e-4;
const RADIUS: &str = "O raio vai de 0,01 m a 100 m.";
const STALE: &str = "A malha mudou depois do cálculo do raio; refaça o gesto.";
const NOTHING: &str = "Selecione componentes para transformar.";
const POSITIVE: &str =
    "Com a edição proporcional, a escala precisa ser maior que zero em X, Y e Z.";
const SINGULAR: &str = "Transformação não invertível; escolha uma escala diferente de zero.";

/// How the share of the motion falls from the selection (1) to the edge of the radius (0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Falloff {
    /// The smoothstep: no crease at the selection nor at the edge. Pulling the waist of an
    /// outline inward keeps it a smooth curve.
    #[default]
    Smooth,
    /// A dome, 1 − t³: nearly everything goes along, then it drops near the edge. The slope at
    /// the edge stays finite, so a low-poly mesh shows no ridge there (a quarter circle would).
    Round,
    /// (1 − t)²: only the nearest follow, for a point or a horn.
    Sharp,
}
impl Falloff {
    pub const ALL: [Falloff; 3] = [Falloff::Smooth, Falloff::Round, Falloff::Sharp];
    /// The weight at t = distance / radius, clamped to [0, 1]: 1 at the selection, 0 at the
    /// edge of the radius, and never rising in between.
    pub fn weight(self, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        let u = 1. - t;
        match self {
            Falloff::Smooth => u * u * (3. - 2. * u),
            Falloff::Round => 1. - t * t * t,
            Falloff::Sharp => u * u,
        }
    }
    /// The largest t whose weight still reaches [`WEIGHT_FLOOR`]: a vertex past `t · radius`
    /// is dropped. Found by bisection on [`Falloff::weight`] itself, so the two agree.
    fn last_t(self) -> f32 {
        let (mut low, mut high) = (0f32, 1f32);
        for _ in 0..40 {
            let mid = 0.5 * (low + high);
            if self.weight(mid) >= WEIGHT_FLOOR {
                low = mid;
            } else {
                high = mid;
            }
        }
        low
    }
}

/// The setting the person chooses: how far the motion reaches and how it falls off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// World metres, from [`MIN_RADIUS`] to [`MAX_RADIUS`].
    pub radius: f32,
    pub falloff: Falloff,
    /// Only vertices joined to the selection by edges, within twice the radius along them.
    pub connected: bool,
}
impl Reach {
    pub fn validate(&self) -> Result<(), String> {
        if !self.radius.is_finite() || !(MIN_RADIUS..=MAX_RADIUS).contains(&self.radius) {
            return Err(RADIUS.into());
        }
        Ok(())
    }
}

/// The world positions and edges of one mesh revision under one world matrix. The editor keeps
/// it while the mesh stays the same, so a click on another vertex only runs [`weights`].
#[derive(Clone, Debug)]
pub struct Field {
    revision: u64,
    world: Mat4,
    /// World positions, in the order of `mesh.data().vertices`.
    positions: Vec<Vec3>,
    /// The neighbours of vertex i are `neighbours[offsets[i]..offsets[i + 1]]`. Edge lengths are
    /// measured during the walk, in 3D or in the view plane.
    offsets: Vec<u32>,
    neighbours: Vec<u32>,
}
impl Field {
    /// O(V + E). The edges are `mesh.data().edges`, as `selection::linked` reads them, so loose
    /// edges join too.
    pub fn new(mesh: &EditableMesh, world: Mat4) -> Field {
        let data = mesh.data();
        let index = &mesh.prepared().vertices;
        let positions: Vec<Vec3> = data
            .vertices
            .iter()
            .map(|v| world.transform_point3(Vec3::from(v.position)))
            .collect();
        let ends: Vec<[u32; 2]> = data
            .edges
            .iter()
            .map(|e| e.vertices.map(|v| index[&v] as u32))
            .collect();
        let mut offsets = vec![0u32; positions.len() + 1];
        for &[a, b] in &ends {
            offsets[a as usize + 1] += 1;
            offsets[b as usize + 1] += 1;
        }
        for i in 1..offsets.len() {
            offsets[i] += offsets[i - 1];
        }
        let mut next: Vec<u32> = offsets[..positions.len()].to_vec();
        let mut neighbours = vec![0u32; ends.len() * 2];
        for &[a, b] in &ends {
            for (from, to) in [(a, b), (b, a)] {
                let slot = next[from as usize] as usize;
                neighbours[slot] = to;
                next[from as usize] += 1;
            }
        }
        Field {
            revision: mesh.revision(),
            world,
            positions,
            offsets,
            neighbours,
        }
    }
    /// Whether this field still describes `mesh` placed by `world`.
    pub fn matches(&self, mesh: &EditableMesh, world: Mat4) -> bool {
        self.revision == mesh.revision() && self.world == world
    }
    /// Logical allocation estimate, as `EditableMesh::estimated_bytes`.
    pub fn estimated_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.positions.capacity() * std::mem::size_of::<Vec3>()
            + (self.offsets.capacity() + self.neighbours.capacity()) * std::mem::size_of::<u32>()
    }
    fn around(&self, vertex: u32) -> impl Iterator<Item = u32> + '_ {
        let range =
            self.offsets[vertex as usize] as usize..self.offsets[vertex as usize + 1] as usize;
        self.neighbours[range].iter().copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Affected {
    index: u32,
    id: ComponentId,
    weight: f32,
}

/// Each vertex's share of one gesture's motion. Selection order does not change it.
#[derive(Clone, Debug, PartialEq)]
pub struct Weights {
    revision: u64,
    /// Vertex indexes of the selection, ascending: the whole motion.
    selected: Vec<u32>,
    /// The other vertices that move, by ascending index, with WEIGHT_FLOOR ≤ weight ≤ 1. A
    /// weight of 1 is a vertex at distance 0, such as the twin behind a selected vertex when
    /// measured in a view plane.
    affected: Vec<Affected>,
    nearest_outside: Option<f32>,
}
impl Weights {
    /// How many vertices the selection takes along.
    pub fn affected(&self) -> usize {
        self.affected.len()
    }
    /// How many vertices the selection has.
    pub fn selected(&self) -> usize {
        self.selected.len()
    }
    /// The vertices taken along and their weights, by ascending vertex index.
    pub fn iter(&self) -> impl Iterator<Item = (ComponentId, f32)> + '_ {
        self.affected.iter().map(|a| (a.id, a.weight))
    }
    /// When nothing is taken along: the smallest radius that would take another vertex, in
    /// world metres, rounded up by a hundred-thousandth so that this very radius takes it. As
    /// a weight below [`WEIGHT_FLOOR`] is dropped, it is a little past the distance of the
    /// nearest vertex left out (up to 1% for [`Falloff::Sharp`]), or, with only the connected
    /// part, half its edge path when that is longer. It is always above the current radius and
    /// can pass [`MAX_RADIUS`]. None when something is taken along, or when no other vertex
    /// could ever be (all selected, or none joined by edges).
    pub fn nearest_outside(&self) -> Option<f32> {
        self.nearest_outside
    }
    /// Whether these weights were computed for this mesh revision.
    pub fn matches(&self, mesh: &EditableMesh) -> bool {
        self.revision == mesh.revision()
    }
}

/// A static kd-tree over the selected vertices, for the distance to the nearest one. It costs
/// O(S log S) to build and about O(log S) per query while the nearest selected vertex is close;
/// a hash grid would degrade to O(S) per query once the radius is large next to the piece. The
/// worst case measured is half of a 65k-vertex sphere selected under a radius larger than the
/// piece, 0.35 s (the projected one, 0.07 s): far queries visit many cells. See the ignored
/// test `mesh_proportional::proportional_cost_table`.
struct Tree {
    points: Vec<Vec3>,
    /// The split axis of the node stored at each position of `points`.
    axes: Vec<u8>,
}
impl Tree {
    fn new(mut points: Vec<Vec3>) -> Tree {
        let mut axes = vec![0; points.len()];
        Self::build(&mut points, &mut axes);
        Tree { points, axes }
    }
    fn build(points: &mut [Vec3], axes: &mut [u8]) {
        if points.len() <= 1 {
            return;
        }
        let (min, max) = points
            .iter()
            .fold((points[0], points[0]), |(a, b), p| (a.min(*p), b.max(*p)));
        let extent = max - min;
        let axis = if extent.x >= extent.y && extent.x >= extent.z {
            0
        } else if extent.y >= extent.z {
            1
        } else {
            2
        };
        let mid = points.len() / 2;
        points.select_nth_unstable_by(mid, |a, b| a[axis].total_cmp(&b[axis]));
        axes[mid] = axis as u8;
        let (left, rest) = points.split_at_mut(mid);
        let (left_axes, rest_axes) = axes.split_at_mut(mid);
        Self::build(left, left_axes);
        Self::build(&mut rest[1..], &mut rest_axes[1..]);
    }
    /// The squared distance to the nearest point, if it is below `bound` (squared). Pruning
    /// only skips points that are not closer, so the result is the exact minimum.
    fn nearest(&self, query: Vec3, bound: f32) -> Option<f32> {
        let mut best = bound;
        self.search(0, self.points.len(), query, &mut best);
        (best < bound).then_some(best)
    }
    fn search(&self, start: usize, end: usize, query: Vec3, best: &mut f32) {
        if start == end {
            return;
        }
        let mid = start + (end - start) / 2;
        let d = query.distance_squared(self.points[mid]);
        if d < *best {
            *best = d;
        }
        if end - start == 1 {
            return;
        }
        let axis = self.axes[mid] as usize;
        let across = query[axis] - self.points[mid][axis];
        let (near, far) = if across < 0. {
            ((start, mid), (mid + 1, end))
        } else {
            ((mid + 1, end), (start, mid))
        };
        self.search(near.0, near.1, query, best);
        if across * across < *best {
            self.search(far.0, far.1, query, best);
        }
    }
}

/// Multi-source Dijkstra from `seeds` over the field's edges, up to `limit`. An edge is as long
/// as its ends are apart in `points`: the world positions, or their projection on a view plane,
/// the same points the weights measure. `visit` gets each vertex once, in order of path length
/// (ties by index), and stops the walk by returning false.
fn walk(
    field: &Field,
    points: &[Vec3],
    seeds: &[u32],
    limit: f32,
    mut visit: impl FnMut(u32, f32) -> bool,
) {
    let mut best = vec![f32::INFINITY; field.positions.len()];
    // Non-negative floats order like their bits, which keeps the heap total and deterministic.
    let mut heap = BinaryHeap::new();
    for &seed in seeds {
        best[seed as usize] = 0.;
        heap.push(Reverse((0f32.to_bits(), seed)));
    }
    while let Some(Reverse((bits, vertex))) = heap.pop() {
        let path = f32::from_bits(bits);
        if path > best[vertex as usize] {
            continue;
        }
        if path > limit || !visit(vertex, path) {
            return;
        }
        let here = points[vertex as usize];
        for next in field.around(vertex) {
            let reach = path + here.distance(points[next as usize]);
            if reach < best[next as usize] && reach <= limit {
                best[next as usize] = reach;
                heap.push(Reverse((reach.to_bits(), next)));
            }
        }
    }
}

/// Every vertex's share of the motion of `selection`. `view` is the view direction of a ready
/// orthographic view, in world space: distances are then measured in the plane facing it, as
/// the view shows them. None, or a zero direction, measures in 3D.
pub fn weights(
    mesh: &EditableMesh,
    field: &Field,
    selection: &Selection,
    reach: Reach,
    view: Option<Vec3>,
) -> Result<Weights, String> {
    if field.revision != mesh.revision() || field.positions.len() != mesh.data().vertices.len() {
        return Err(STALE.into());
    }
    let index = &mesh.prepared().vertices;
    let mut selected: Vec<u32> = selection
        .vertices(mesh)
        .iter()
        .map(|id| index[id] as u32)
        .collect();
    if selected.is_empty() {
        return Err(NOTHING.into());
    }
    reach.validate()?;
    selected.sort_unstable();
    let points: Cow<[Vec3]> = match view.and_then(Vec3::try_normalize) {
        Some(normal) => field
            .positions
            .iter()
            .map(|p| *p - normal * normal.dot(*p))
            .collect(),
        None => Cow::Borrowed(&field.positions),
    };
    let mut seed = vec![false; points.len()];
    for &i in &selected {
        seed[i as usize] = true;
    }
    let tree = Tree::new(selected.iter().map(|&i| points[i as usize]).collect());
    let radius = reach.radius;
    let mut affected = Vec::new();
    let mut take = |i: u32| {
        if seed[i as usize] {
            return;
        }
        let Some(squared) = tree.nearest(points[i as usize], radius * radius) else {
            return;
        };
        let weight = reach.falloff.weight(squared.sqrt() / radius);
        if weight >= WEIGHT_FLOOR {
            affected.push(Affected {
                index: i,
                id: mesh.data().vertices[i as usize].id,
                weight,
            });
        }
    };
    if reach.connected {
        walk(field, &points, &selected, 2. * radius, |i, _| {
            take(i);
            true
        });
    } else {
        (0..points.len() as u32).for_each(&mut take);
    }
    affected.sort_unstable_by_key(|a| a.index);
    // The second, unbounded query only runs when the status needs it. A vertex at distance d
    // and edge path p enters at the radius max(d / t_last, p / 2): its weight must reach the
    // floor and the gate must reach it. The margin covers the rounding of d / radius and the
    // strict bound of the tree.
    let nearest_outside = if !affected.is_empty() {
        None
    } else {
        let last = reach.falloff.last_t();
        let needed = |distance: f32, path: f32| (distance / last).max(path * 0.5) * (1. + 1e-5);
        if reach.connected {
            let mut best = f32::INFINITY;
            walk(field, &points, &selected, f32::INFINITY, |i, path| {
                if needed(0., path) >= best {
                    return false;
                }
                // needed(d, p) < best implies d < best, as t_last < 1
                if !seed[i as usize]
                    && let Some(squared) = tree.nearest(points[i as usize], best * best)
                {
                    best = best.min(needed(squared.sqrt(), path));
                }
                true
            });
            best.is_finite().then_some(best)
        } else {
            (0..points.len())
                .filter(|&i| !seed[i])
                .filter_map(|i| tree.nearest(points[i], f32::INFINITY))
                .min_by(f32::total_cmp)
                .map(|squared| needed(squared.sqrt(), 0.))
        }
    };
    Ok(Weights {
        revision: mesh.revision(),
        selected,
        affected,
        nearest_outside,
    })
}

/// A component motion as the gizmo and the card give it, in the space it was given in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Move(Vec3),
    /// Euler XYZ degrees, as the card and the gizmo store them.
    Rotate {
        center: Vec3,
        degrees: Vec3,
    },
    Scale {
        center: Vec3,
        factor: Vec3,
    },
}
impl Motion {
    /// The motion at weight `w`, 1 being the whole motion. At 1 it is built with the editor's
    /// own expression, in the same order, so the selection moves bit for bit as without the
    /// proportional editing. A rotation scales its angles: neighbours turn along the arc, at
    /// their distance from the pivot, and a 270° turn takes them 135° the same way, where a
    /// slerp would take the short way back. A scale goes `f·w + (1 − w)`, exact at w = 1.
    pub fn at(&self, w: f32) -> Mat4 {
        let share = |v: Vec3| if w == 1. { v } else { v * w };
        match *self {
            Motion::Move(offset) => Mat4::from_translation(share(offset)),
            Motion::Rotate { center, degrees } => {
                let degrees = share(degrees);
                Mat4::from_translation(center)
                    * Mat4::from_quat(Quat::from_euler(
                        EulerRot::XYZ,
                        degrees.x.to_radians(),
                        degrees.y.to_radians(),
                        degrees.z.to_radians(),
                    ))
                    * Mat4::from_translation(-center)
            }
            Motion::Scale { center, factor } => {
                let factor = if w == 1. {
                    factor
                } else {
                    factor * w + Vec3::splat(1. - w)
                };
                Mat4::from_translation(center)
                    * Mat4::from_scale(factor)
                    * Mat4::from_translation(-center)
            }
        }
    }
}

/// `delta` taken from `space` to the mesh's own coordinates, as the editor does in Global.
fn conjugate(delta: Mat4, space: Mat4, inverse: Mat4) -> Mat4 {
    if space == Mat4::IDENTITY {
        delta
    } else {
        inverse * delta * space
    }
}

/// `mesh` with the selection moved by `motion` and the vertices around it by their share.
/// `space` is the piece's world matrix when the motion is Global and IDENTITY when it is Local:
/// each vertex then gets `space⁻¹ · motion.at(w) · space`. With nothing taken along, the result
/// is bit for bit the one of `edit::transform` with the editor's matrix. As there, UVs are kept,
/// authored corner normals are cleared, and the result is validated whole.
pub fn transform(
    mesh: &EditableMesh,
    weights: &Weights,
    motion: Motion,
    space: Mat4,
) -> Result<EditableMesh, String> {
    if !weights.matches(mesh) {
        return Err(STALE.into());
    }
    // With f < 0 the share f·w + (1 − w) crosses 0 at w = 1/(1 − f): a ring of neighbours
    // would collapse flat. Mirroring stays available with the switch off.
    if let Motion::Scale { factor, .. } = motion
        && factor.cmple(Vec3::ZERO).any()
    {
        return Err(POSITIVE.into());
    }
    let inverse = if space == Mat4::IDENTITY {
        space
    } else {
        space.inverse()
    };
    let seed = conjugate(motion.at(1.), space, inverse);
    if seed == Mat4::IDENTITY {
        return Ok(mesh.clone());
    }
    if !seed.is_finite() || seed.determinant().abs() < 1e-8 {
        return Err(SINGULAR.into());
    }
    let mut data = mesh.data().clone();
    for &i in &weights.selected {
        let v = &mut data.vertices[i as usize];
        v.position = seed.transform_point3(Vec3::from(v.position)).to_array();
    }
    for a in &weights.affected {
        let delta = if a.weight == 1. {
            seed
        } else {
            conjugate(motion.at(a.weight), space, inverse)
        };
        let v = &mut data.vertices[a.index as usize];
        v.position = delta.transform_point3(Vec3::from(v.position)).to_array();
    }
    for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
        corner.normal = None;
    }
    EditableMesh::new(data)
}
