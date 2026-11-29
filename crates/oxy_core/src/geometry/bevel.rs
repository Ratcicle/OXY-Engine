//! Convex edge/corner bevels with circular profiles. This module holds what every bevel
//! shares: the entry points, the refusals and the preconditions, checked in a fixed order
//! before anything is cut, and the closing of the result. The rounding itself is done by
//! clipping the piece with the planes of each profile (`clip`).
use super::{
    ComponentId as Id, EditableMesh,
    operations::Output,
    pair,
    selection::{Mode, Selection},
};
use glam::Vec3;
use std::collections::HashSet;
use std::time::{Duration, Instant};

mod clip;
// The analysis of the strips (mapas/estudio/arredondar/desenho.md, stage 2): only its tests use
// it until the strips are built and the route chosen (stage 3).
#[allow(dead_code)]
mod ends;
#[allow(dead_code)]
mod fan;

/// How long the editor's preview may take before it stops and refuses. The cost is the number
/// of profile planes times the size of the piece, at a per-face price that changes tenfold
/// between a small piece and a dense one, so no count of components or planes predicts it:
/// time does. 0.2 s keeps eight cube corners at 12 segments (0.13 s) and stops them at 16
/// (0.27 s) or a 256 x 128 cylinder rim (0.8 s for 16 edges). Measured by the ignored test
/// `mesh_bevel_cost::bevel_cost_table`.
pub const PREVIEW_LIMIT: Duration = Duration::from_millis(200);
/// How many segments a bevel takes.
pub const SEGMENTS: std::ops::RangeInclusive<u32> = 1..=16;
const REACH: &str = "O arredondamento alcançaria outro vértice. Reduza a largura.";
const JUNCTION: &str = "O arredondamento não fecha de forma limpa nesta junção. Reduza a largura ou triangule as faces em volta da quina.";
fn relative_scale(mesh: &EditableMesh, surface: &HashSet<Id>) -> f32 {
    let (min, max) = mesh
        .data()
        .vertices
        .iter()
        .filter(|v| surface.contains(&v.id))
        .fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(a, b), v| (a.min(Vec3::from(v.position)), b.max(Vec3::from(v.position))),
        );
    (max - min).length().max(1e-5)
}
pub fn apply(
    mesh: &EditableMesh,
    selection: &Selection,
    width: f32,
    segments: u32,
) -> Result<Output, String> {
    apply_within(mesh, selection, width, segments, None)
}
/// Why a bevel was refused and, when the rounding of one selected corner stopped it, where:
/// agents read the components by number, the editor shows the message alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub message: String,
    /// The selected edge or vertex whose rounding was refused.
    pub component: Option<Id>,
    /// The vertex of the piece its rounding would reach.
    pub reached: Option<Id>,
    /// When the vertex it would reach is one the bevel itself makes: the selected edges or
    /// vertices whose rounding makes it.
    pub reached_from: Vec<Id>,
    /// About the widest bevel that keeps clear of that vertex, written by [`below`]: only for a
    /// vertex of the piece (`reached`), since one the bevel makes moves with the width.
    pub clears: Option<String>,
}
impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Self {
            message,
            component: None,
            reached: None,
            reached_from: Vec::new(),
            clears: None,
        }
    }
}
impl From<&str> for Refusal {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}
/// `limit` with as few decimals (4 to 8) as show it, rounded down, so that the number shown is
/// accepted where `limit` itself is not.
pub fn below(limit: f32) -> String {
    for decimals in 4..=8 {
        let scale = 10f64.powi(decimals);
        let mut shown = (f64::from(limit) * scale).floor();
        if (shown / scale) as f32 >= limit {
            shown -= 1.;
        }
        if shown > 0. {
            return format!("{:.*}", decimals as usize, shown / scale);
        }
    }
    "0".into()
}
/// The refusal of a bevel that ran past its time limit.
fn too_slow(limit: Duration) -> String {
    let seconds = format!("{:.1}", limit.as_secs_f32()).replace('.', ",");
    format!(
        "Esta prévia levaria mais de {seconds} s nesta peça e foi interrompida para o editor não travar. Selecione menos arestas ou vértices, ou use menos segmentos."
    )
}
/// `apply` that stops and refuses once it has run for `limit`: the editor recomputes the
/// preview on every change of a value, on the thread that draws the window.
pub fn apply_within(
    mesh: &EditableMesh,
    selection: &Selection,
    width: f32,
    segments: u32,
    limit: Option<Duration>,
) -> Result<Output, String> {
    apply_detailed(mesh, selection, width, segments, limit).map_err(|refusal| refusal.message)
}
/// [`apply_within`], telling where the bevel stopped when one selected corner stopped it.
pub fn apply_detailed(
    mesh: &EditableMesh,
    selection: &Selection,
    width: f32,
    segments: u32,
    limit: Option<Duration>,
) -> Result<Output, Refusal> {
    let clock = Clock {
        start: Instant::now(),
        limit,
    };
    if !matches!(selection.mode, Mode::Edge | Mode::Vertex) || selection.ids.is_empty() {
        return Err("Arredondar aceita arestas ou vértices convexos selecionados.".into());
    }
    if !SEGMENTS.contains(&segments) || !width.is_finite() || width <= 0. {
        return Err("Use largura positiva e de 1 a 16 segmentos.".into());
    }
    if mesh
        .prepared()
        .incident_faces
        .iter()
        .any(|faces| faces.len() == 1)
    {
        return Err(
            "Arredondar requer uma superfície fechada nesta versão. Uma aresta pertence a uma abertura; feche essa borda antes de continuar. Componentes soltos não serão removidos."
                .into(),
        );
    }
    let touched: HashSet<_> = selection.vertices(mesh).into_iter().collect();
    if mesh.data().faces.iter().any(|face| {
        mesh.prepared().folded.contains(&face.id)
            && face.corners.iter().any(|c| touched.contains(&c.vertex))
    }) {
        return Err(
            "Arredondar precisa de faces planas em volta da quina. Triangule as faces dobradas ou desfaça a dobra."
                .into(),
        );
    }
    // Provenance is captured before clipping: an authored loose component must never be
    // mistaken for a disposable point/edge created or replaced by this surface operation.
    let surface: HashSet<_> = mesh
        .data()
        .faces
        .iter()
        .flat_map(|f| f.corners.iter().map(|c| c.vertex))
        .collect();
    let loose_edges: HashSet<_> = mesh
        .data()
        .edges
        .iter()
        .enumerate()
        .filter(|(i, _)| mesh.prepared().incident_faces[*i].is_empty())
        .map(|(_, e)| e.id)
        .collect();
    let protected_vertices: HashSet<_> = mesh
        .data()
        .vertices
        .iter()
        .filter(|v| !surface.contains(&v.id))
        .map(|v| v.id)
        .chain(
            mesh.data()
                .edges
                .iter()
                .filter(|e| loose_edges.contains(&e.id))
                .flat_map(|e| e.vertices),
        )
        .collect();
    let scale = relative_scale(mesh, &surface);
    let tolerance = scale * 1e-5;
    let piece = Piece {
        loose_edges,
        protected_vertices,
        tolerance,
    };
    let mut data = clip::cut(mesh, selection, width, segments, &piece, &clock)?;
    let Piece {
        loose_edges,
        protected_vertices,
        ..
    } = piece;
    let old_faces = mesh
        .data()
        .faces
        .iter()
        .map(|f| f.id)
        .collect::<HashSet<_>>();
    let used = data
        .faces
        .iter()
        .flat_map(|f| f.corners.iter().map(|c| c.vertex))
        .collect::<HashSet<_>>();
    data.vertices
        .retain(|v| used.contains(&v.id) || protected_vertices.contains(&v.id));
    let used_edges = data
        .faces
        .iter()
        .flat_map(|f| {
            f.corners
                .iter()
                .zip(f.corners.iter().cycle().skip(1))
                .take(f.corners.len())
                .map(|(a, b)| pair([a.vertex, b.vertex]))
        })
        .collect::<HashSet<_>>();
    data.edges
        .retain(|e| loose_edges.contains(&e.id) || used_edges.contains(&pair(e.vertices)));
    data.complete_edges()?;
    let mesh = EditableMesh::new(data)?;
    if mesh.prepared().incident_faces.iter().any(|f| f.len() == 1) {
        return Err(Refusal::from(
            "A seleção não produziu uma junção fechada; a malha original foi preservada.",
        ));
    }
    let new_faces = mesh
        .data()
        .faces
        .iter()
        .filter(|f| !old_faces.contains(&f.id))
        .map(|f| f.id)
        .collect::<Vec<_>>();
    Ok(Output {
        mesh,
        selection: Selection {
            mode: Mode::Face,
            ids: new_faces.clone(),
            through: selection.through,
        },
        new_faces,
    })
}
/// What the preconditions found about the piece, for the rounding and the closing.
struct Piece {
    /// Edges without faces: authored, never replaced by the bevel.
    loose_edges: HashSet<Id>,
    /// Vertices outside the surface and the ends of loose edges, which the bevel never removes.
    protected_vertices: HashSet<Id>,
    /// The distance below which two points count as one: 1e-5 of the diagonal of the box
    /// around the surface.
    tolerance: f32,
}
/// The time a bevel may run, checked before each step whose cost grows with the piece.
struct Clock {
    start: Instant,
    limit: Option<Duration>,
}
impl Clock {
    /// The refusal of a bevel that has run for its whole limit.
    fn check(&self) -> Result<(), Refusal> {
        match self.limit {
            Some(limit) if self.start.elapsed() >= limit => Err(too_slow(limit).into()),
            _ => Ok(()),
        }
    }
}
