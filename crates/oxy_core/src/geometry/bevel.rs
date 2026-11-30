//! Convex edge/corner bevels with circular profiles. This module holds what every bevel
//! shares: the entry points, the refusals and the preconditions, checked in a fixed order
//! before anything is cut, the choice of the path and the closing of the result, with the
//! safety net both paths pass.
//!
//! Two paths round (mapas/estudio/arredondar/desenho.md): the strips (`ends` analyses each end,
//! `strips` builds, `checks` checks) for chains and loops of edges whose ends they know how to
//! finish, and the clip of before (`clip`) for vertices, knots of three or more edges and the
//! ends the strips do not build. The path depends on the selection and the shape of the piece
//! only, never on the width.
use super::{
    ComponentId as Id, EditableMesh, MeshData,
    operations::Output,
    pair,
    selection::{Mode, Selection},
};
use glam::Vec3;
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

mod checks;
mod clip;
mod ends;
mod fan;
mod sectors;
mod strips;

pub use ends::StepWhy;

/// How long the editor's preview may take before it stops and refuses. By the clip (vertices
/// and knots of three or more edges) the cost is the number of profile planes times the size
/// of the piece, at a per-face price that changes tenfold between a small piece and a dense
/// one, so no count of components or planes predicts it: time does. 0.2 s keeps eight cube
/// corners at 12 segments (0.13 s) and stops them at 16 (0.27 s). By the strips (chains and
/// loops) the segments and the selection hardly count, and writing and checking the piece is
/// most of it: both caps of the smooth handle take 0.002 s, a 256-sided rim 0.02 s to 0.05 s
/// with 1 to 16 segments on a cylinder of 258 faces, and 0.17 s to 0.2 s on one of 32770
/// faces (256 x 128). Measured by the ignored test `mesh_bevel_cost::bevel_cost_table`.
pub const PREVIEW_LIMIT: Duration = Duration::from_millis(200);
/// How near straight, in degrees, the outline beside the end of a rounded edge may go on for
/// the strips to end it in a step rather than slide onto the edge beside it.
pub const STRAIGHT_DEGREES: f64 = 2.;
/// The least a rounded edge may cross the plane its end lies in, as the sine of the angle
/// between them (|m·d|): below it the section carried along the edge onto the plane runs off
/// far away, so an end whose face beyond runs that near along the edge steps instead.
const CROSSING: f64 = 0.1;
/// [`CROSSING`] in degrees (about 5.7°), for the catalog: the other half of "nearly straight".
pub fn crossing_degrees() -> f64 {
    CROSSING.asin().to_degrees()
}
/// How many segments a bevel takes.
pub const SEGMENTS: std::ops::RangeInclusive<u32> = 1..=16;
const REACH: &str = "O arredondamento alcançaria outro vértice. Reduza a largura.";
const JUNCTION: &str = "O arredondamento não fecha de forma limpa nesta junção. Reduza a largura ou triangule as faces em volta da quina.";
/// The clip refused a selection that also has an end only the strips round.
const MIXED: &str = "Esta seleção junta três ou mais arestas num canto e também passa por uma quina côncava ou por uma borda que continua quase reta. Arredonde primeiro as arestas do contorno, sem as que se cruzam nos cantos, e depois as outras, em outra operação.";
/// The strips reach a vertex at the width asked and at every width below it.
const NO_WIDTH: &str = "O arredondamento não fecha nesta ponta com esta largura nem com uma menor. Selecione também a aresta vizinha nessa ponta, para as duas se juntarem na quina.";
/// The strips of two selected edges overlap at the width asked, and the search below it found
/// no width that rounds. The search is not a proof (a slide that stops fitting makes a step that
/// may round again further down), so the message says what was tried, not that none passes.
const NO_ROOM: &str = "O arredondamento de uma aresta se sobreporia ao de outra com esta largura, e nenhuma largura menor experimentada passou. Arredonde essas arestas em operações separadas.";
/// How many narrower widths, each half the last, a refusal that says no width passes tries
/// before saying it.
const NARROWER: usize = 12;
/// The clip reaches, at every width, a vertex in line with the rounded edge beyond its end.
const NO_WIDTH_LINE: &str = "Nenhuma largura passa nesta seleção: a quina segue reta além da ponta de uma aresta, e o arredondamento dela alcançaria o vértice seguinte com qualquer largura. Arredonde as arestas que seguem em linha numa operação, sem as que se cruzam nos cantos, e as outras em outra.";
/// The clip reaches, at every width, a vertex as far out as the selected edge itself.
const NO_WIDTH_EDGE: &str = "Nenhuma largura passa nesta seleção: o arredondamento de uma aresta alcançaria outro vértice com qualquer largura, porque esse vértice fica tão para fora da peça quanto a própria quina. Tire essa aresta da seleção, ou mova ou dissolva o vértice.";
/// The clip reaches, at every width, a vertex as far out as the selected vertex itself.
const NO_WIDTH_VERTEX: &str = "Nenhuma largura passa nesta seleção: o arredondamento de um vértice alcançaria outro vértice com qualquer largura, porque o outro fica tão para fora da peça quanto o próprio canto. Tire da seleção o vértice que o alcança, ou mova ou dissolva o outro.";
/// The width asked is under the least distance the strips keep between two points.
const SMALL: &str = "A largura é pequena demais para esta peça: o arredondamento não fecha nesta ponta. Use uma largura maior.";
/// A face the strips redo would pass the most corners a face may have.
const CORNERS: &str = "O arredondamento deixaria uma face com mais de 512 cantos. Use menos segmentos ou arredonde menos arestas em volta dessa face.";
/// The strips would overlap themselves; `fits` is the widest width checked to pass, as [`below`]
/// writes it.
fn overlap(fits: &str) -> String {
    format!(
        "Largura excessiva: use no máximo {} unidade(s) nesta seleção para evitar sobreposição.",
        comma(fits)
    )
}
/// A number written by [`below`] as the refusals say it to the person, with the decimal comma.
pub(super) fn comma(number: &str) -> String {
    number.replace('.', ",")
}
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
    /// When the vertex it would reach is one the bevel itself makes, or the strips of other
    /// selected edges are what it would overlap: those selected edges or vertices.
    pub reached_from: Vec<Id>,
    /// About the widest bevel that keeps clear of that vertex, written by [`below`]: only for a
    /// vertex of the piece (`reached`), since one the bevel makes moves with the width.
    pub clears: Option<String>,
    /// A width checked to pass, when the bevel found one: the number that `clears` or the
    /// message shows. None where the width offered is an estimate: the clip's width that keeps
    /// clear of a vertex, and its rule of 45 % when checking it ran out of time.
    pub fits: Option<f32>,
    /// For the clip's estimate of the widest width: the edge of the piece whose length sets it
    /// (45 % of it), the shortest at the corners of `component`, and that length.
    pub shortest: Option<(Id, f32)>,
}
impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Self {
            message,
            component: None,
            reached: None,
            reached_from: Vec::new(),
            clears: None,
            fits: None,
            shortest: None,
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
    rounded(mesh, selection, width, segments, limit, false).map(|(output, _)| output)
}
/// [`apply_detailed`] with the ends that stepped, as [`Plan::steps`] tells them, for the notes
/// to agents: read from the analysis the bevel already made, so they cost no search of the
/// widest width and stay within `limit` but for one pass over the selected edges.
pub fn apply_with_steps(
    mesh: &EditableMesh,
    selection: &Selection,
    width: f32,
    segments: u32,
    limit: Option<Duration>,
) -> Result<(Output, Vec<Step>), Refusal> {
    rounded(mesh, selection, width, segments, limit, true)
}
/// The bevel of [`apply_detailed`], with the ends that step when `noted`.
fn rounded(
    mesh: &EditableMesh,
    selection: &Selection,
    width: f32,
    segments: u32,
    limit: Option<Duration>,
    noted: bool,
) -> Result<(Output, Vec<Step>), Refusal> {
    let clock = Clock {
        start: Instant::now(),
        limit,
    };
    let (piece, surface) = prepare(mesh, selection, width, segments)?;
    let analysis = ends::Analysis::new(mesh, selection, segments)?;
    if analysis.route == ends::Route::Strips {
        let strips = Strips::new(mesh, selection, &analysis, &piece, &surface, clock);
        let output = strips.round(width)?;
        let steps = if noted {
            steps_at(mesh, &analysis, width, piece.tolerance)
        } else {
            Vec::new()
        };
        return Ok((output, steps));
    }
    let tolerance = piece.tolerance;
    // When the clip refuses a selection with a knot that also has an end only the strips round,
    // the refusal says to split the selection (desenho.md 2.3): nothing the clip accepts changes.
    // Whether an end is one only the strips round depends on the width, so it is read at the
    // width the clip ran at, the one asked or the one the rule of 45 % offers.
    let mixed = |refusal: Refusal, width: f32| {
        let timed = refusal.message == too_slow(clock.limit.unwrap_or_default());
        if timed || refusal.message.starts_with("Largura excessiva") || !analysis.has_knot() {
            return refusal;
        }
        match analysis
            .at(mesh, f64::from(width), f64::from(tolerance))
            .strips_only
        {
            Some(edge) => {
                let mut refusal = Refusal::from(MIXED);
                refusal.component = Some(edge);
                refusal
            }
            None => refusal,
        }
    };
    let attempt = |width: f32| {
        let data = clip::cut(mesh, selection, width, segments, &piece, &clock)
            .map_err(|refusal| mixed(refusal, width))?;
        close(mesh, selection, data, &piece, &BTreeMap::new())
            .map_err(|refusal| mixed(refusal, width))
    };
    let mut refusal = match attempt(width) {
        Ok(output) => return Ok((output, Vec::new())),
        Err(refusal) => refusal,
    };
    let slow = too_slow(clock.limit.unwrap_or_default());
    let mut at = width;
    // The rule of 45 % of the shortest edge stops a width before anything is cut, and offers
    // the widest one it lets through. That width is checked here, so that a refusal never offers
    // one another check refuses: when it passes, the number is no longer an estimate; when it
    // does not, its refusal is the one that tells what to change (a width under it, or none).
    if refusal.message.starts_with("Largura excessiva")
        && let Some((offered, text)) = clip::offered(mesh, selection, &piece)
        && offered < width
    {
        match checked_offer(refusal, offered, &text, attempt(offered).map(|_| ()), &slow) {
            Ok(refusal) => return Err(refusal),
            Err(other) => {
                refusal = other;
                at = offered;
            }
        }
    }
    Err(narrower(&attempt, refusal, at, 10. * tolerance, &slow))
}
/// The refusal of the rule of 45 % once the width it offers, `offered` (`text` as [`below`]
/// writes it), was tried (`tried`): Ok with the refusal to give, the width offered checked
/// when it rounded, or the estimate, said as one, when trying it ran out of time (`slow`); Err
/// with the refusal of the width offered, which is the one that tells what to change.
fn checked_offer(
    mut refusal: Refusal,
    offered: f32,
    text: &str,
    tried: Result<(), Refusal>,
    slow: &str,
) -> Result<Refusal, Refusal> {
    match tried {
        Ok(()) => {
            refusal.message = overlap(text);
            refusal.fits = Some(offered);
            Ok(refusal)
        }
        Err(other) if other.message != slow => Err(other),
        Err(_) => Ok(refusal),
    }
}
/// A refusal of the clip at `width` that says no width passes, said only once narrower widths,
/// each half the last down to `least` (the least distance the bevel keeps between points), were
/// refused too: the clip finds that a vertex stays above the corner's planes at every width,
/// but a cut at a narrower width may no longer meet the face that holds it. The first narrower
/// width that rounds is offered instead, checked, as the width that keeps clear of the vertex;
/// out of time (`slow`), the refusal says so. Any other refusal stays as it is.
fn narrower(
    attempt: &impl Fn(f32) -> Result<Output, Refusal>,
    mut refusal: Refusal,
    width: f32,
    least: f32,
    slow: &str,
) -> Refusal {
    if ![NO_WIDTH_LINE, NO_WIDTH_EDGE, NO_WIDTH_VERTEX].contains(&refusal.message.as_str()) {
        return refusal;
    }
    let found = halving(width, least, |w| match attempt(w) {
        Ok(_) => Ok(true),
        Err(other) if other.message == slow => Err(other),
        Err(_) => Ok(false),
    });
    match found {
        Ok(Some((fits, text))) => {
            refusal.message = REACH.into();
            refusal.clears = Some(text);
            refusal.fits = Some(fits);
            refusal
        }
        Ok(None) => refusal,
        Err(slow) => slow,
    }
}
/// The first of up to [`NARROWER`] widths, each half the last below `width` and over `least`,
/// that `rounds` (true when the bevel passes at it), and that number as [`below`] writes it.
/// None when it refuses them all; Err with what `rounds` gave when it ran out of time.
fn halving(
    width: f32,
    least: f32,
    mut rounds: impl FnMut(f32) -> Result<bool, Refusal>,
) -> Result<Option<(f32, String)>, Refusal> {
    let mut candidate = width;
    for _ in 0..NARROWER {
        let text = below(candidate * 0.5);
        candidate = text.parse().unwrap_or(0.);
        if candidate <= least {
            break;
        }
        if rounds(candidate)? {
            return Ok(Some((candidate, text)));
        }
    }
    Ok(None)
}
/// The preconditions every bevel checks first, in this order, and what they found about the
/// piece: the rest of [`Piece`] and the surface (the vertices some face uses).
fn prepare(
    mesh: &EditableMesh,
    selection: &Selection,
    width: f32,
    segments: u32,
) -> Result<(Piece, HashSet<Id>), Refusal> {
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
    let piece = Piece {
        loose_edges,
        protected_vertices,
        tolerance: scale * 1e-5,
        scale,
    };
    Ok((piece, surface))
}
/// Which path a bevel takes ([`plan`]). It depends on the selection and the shape of the piece,
/// never on the width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Strips along each rounded edge: chains and loops of edges whose ends they finish.
    Strips,
    /// The clip: vertices, three or more edges at a corner, and the ends only it takes.
    Cuts,
}
/// A rounded edge that ends in a step: a flat face closes it at `vertex`, which stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// The selected edge.
    pub edge: Id,
    /// Its end that steps.
    pub vertex: Id,
    pub why: StepWhy,
}
/// What a bevel would do, found without building it at the width asked: for the Estúdio's card
/// and the notes to agents.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub route: Route,
    /// The ends that step at the width asked, in the order the selection first reaches them;
    /// the clip makes none.
    pub steps: Vec<Step>,
    /// The widest width the bevel takes, the same whatever width is asked. By the strips it is
    /// checked to round; by the clip it is the estimate of its rule of 45 % of the shortest
    /// edge at each corner, which other corners may still limit. None when no width rounds, or
    /// when the search ran past its time limit ([`Plan::stopped`]).
    pub max_width: Option<f32>,
    /// The search of the widest width ran past the time limit of [`plan`]: `max_width` is None
    /// and says nothing about the widths that round.
    pub stopped: bool,
}
/// The plan of rounding `selection` at `width` with `segments`: the route, the ends that step
/// and the widest width. Refused as the bevel is when no width changes the refusal: the
/// preconditions, and a junction the strips cannot close. A width past the room is no refusal
/// here, since the plan tells the widest one. It costs the analysis and, by the strips, the
/// search of the widest width, which builds the bevel once or a few times: the card asks for it
/// when the selection or the segments change, not on every frame. That search stops once the
/// plan has run for `limit` (as a bevel does, from the start of the plan) and then tells no
/// widest width; the route and the steps, which cost the analysis only, are always told.
pub fn plan(
    mesh: &EditableMesh,
    selection: &Selection,
    width: f32,
    segments: u32,
    limit: Option<Duration>,
) -> Result<Plan, Refusal> {
    let clock = Clock {
        start: Instant::now(),
        limit,
    };
    let (piece, surface) = prepare(mesh, selection, width, segments)?;
    let analysis = ends::Analysis::new(mesh, selection, segments)?;
    if analysis.route != ends::Route::Strips {
        return Ok(Plan {
            route: Route::Cuts,
            steps: Vec::new(),
            max_width: clip::widest(mesh, selection, &piece),
            stopped: false,
        });
    }
    let steps = steps_at(mesh, &analysis, width, piece.tolerance);
    let strips = Strips::new(mesh, selection, &analysis, &piece, &surface, clock);
    let max_width = strips.widest();
    // A width found was checked by a whole bevel that started within the limit (once the
    // clock runs out every later step stops), so only an empty answer can be a stopped one.
    let stopped = max_width.is_none() && strips.clock.check().is_err();
    Ok(Plan {
        route: Route::Strips,
        steps,
        max_width,
        stopped,
    })
}
/// The ends that step at `width` by the strips, in the order the selection first reaches them.
fn steps_at(
    mesh: &EditableMesh,
    analysis: &ends::Analysis,
    width: f32,
    tolerance: f32,
) -> Vec<Step> {
    analysis
        .at(mesh, f64::from(width), f64::from(tolerance))
        .ends
        .iter()
        .filter(|end| end.kind == ends::Kind::Step)
        .filter_map(|end| {
            Some(Step {
                edge: analysis.frames[end.frames[0]].id,
                vertex: end.vertex,
                why: end.why?,
            })
        })
        .collect()
}
/// How far, in radians, the fold of an edge that goes on along a curve may differ from the
/// fold of the edge before it.
const CURVE_FOLD: f64 = 10. * std::f64::consts::PI / 180.;
/// The edge that goes on from `edge` (an index) past its end `vertex` along the curve it
/// rounds, for [`super::selection::along_curve`]: the next edge of one of its two sectors
/// (runs of coplanar faces) at the vertex, where the outline turns less than `max_turn`
/// radians either way, convex, with a fold within [`CURVE_FOLD`] of the fold of `edge`. None
/// where no edge or more than one goes on. `edges` are the edges at the vertex.
pub(super) fn continues(
    mesh: &EditableMesh,
    edges: &[usize],
    edge: usize,
    vertex: Id,
    max_turn: f64,
) -> Option<usize> {
    let fan = fan::around(mesh, vertex, edges)?.merged();
    let count = fan.spokes.len();
    let at = fan.spokes.iter().position(|s| s.edge == edge)?;
    let before = |i: usize| (i + count - 1) % count;
    let fold = |i: usize| {
        fan.spokes[before(i)]
            .normal
            .dot(fan.spokes[i].normal)
            .clamp(-1., 1.)
            .acos()
    };
    let own = fold(at);
    // The sector after the edge leads to the next spoke's edge, the one before it to the
    // previous spoke's.
    let mut found = [(at, fan.next(at)), (before(at), before(at))]
        .into_iter()
        .filter(|&(sector, next)| {
            let spoke = &fan.spokes[next];
            next != at
                && (std::f64::consts::PI - fan.spokes[sector].angle).abs() < max_turn
                && spoke.convex
                && !spoke.flat
                && (fold(next) - own).abs() < CURVE_FOLD
        })
        .map(|(_, next)| fan.spokes[next].edge);
    let first = found.next()?;
    found.all(|other| other == first).then_some(first)
}
/// A bevel by strips, at any width.
struct Strips<'a> {
    mesh: &'a EditableMesh,
    selection: &'a Selection,
    analysis: &'a ends::Analysis,
    piece: &'a Piece,
    lattice: checks::Lattice,
    clock: Clock,
}
impl<'a> Strips<'a> {
    fn new(
        mesh: &'a EditableMesh,
        selection: &'a Selection,
        analysis: &'a ends::Analysis,
        piece: &'a Piece,
        surface: &HashSet<Id>,
        clock: Clock,
    ) -> Self {
        Self {
            mesh,
            selection,
            analysis,
            piece,
            lattice: checks::Lattice::new(mesh, surface),
            clock,
        }
    }
    /// The construction at `width`: the analysis, the slices and the polygons, everything that
    /// tells a width apart before the bevel is written.
    fn built(&self, width: f32) -> Result<strips::Built, Failure> {
        self.clock.check().map_err(Failure::Slow)?;
        let tolerance = f64::from(self.piece.tolerance);
        let plan = self.analysis.at(self.mesh, f64::from(width), tolerance);
        if !plan.limits.is_empty() {
            return Err(Failure::Limits(plan.limits));
        }
        let limits = checks::slices(self.analysis, &plan, &self.lattice, tolerance);
        if !limits.is_empty() {
            return Err(Failure::Limits(limits));
        }
        let built = strips::build(self.mesh, self.analysis, &plan)?;
        if let Some(limit) = checks::simple(self.mesh, &built, 10. * tolerance) {
            return Err(Failure::Limits(vec![limit]));
        }
        Ok(built)
    }
    /// The whole bevel at `width`.
    fn attempt(&self, width: f32) -> Result<Output, Failure> {
        let built = self.built(width)?;
        // A width offered is one the whole bevel takes: the triangulation and the safety net
        // of the closing refuse some that pass the checks above.
        let (data, owners) =
            strips::assemble(self.mesh, &built).map_err(|m| Failure::Refused(m.into()))?;
        close(self.mesh, self.selection, data, self.piece, &owners).map_err(Failure::Refused)
    }
    /// Rounds at `width`; when the bevel stops, the refusal of the first thing that stopped
    /// it, with the widest width checked to pass, closing included.
    fn round(&self, width: f32) -> Result<Output, Refusal> {
        let limits = match self.attempt(width) {
            Ok(output) => return Ok(output),
            Err(Failure::Slow(refusal) | Failure::Refused(refusal)) => return Err(refusal),
            Err(Failure::Limits(limits)) => limits,
        };
        let offer = match offer(&|w| self.attempt(w), width, &limits)? {
            // The search goes down from the least width the limits let through, and a slide that
            // stops fitting makes a step that may round again: before saying that no width
            // passes, the widths each half the last below the one asked are tried too.
            None => halving(width, 10. * self.piece.tolerance, |w| {
                match self.attempt(w) {
                    Ok(_) => Ok(true),
                    Err(Failure::Slow(refusal)) => Err(refusal),
                    Err(_) => Ok(false),
                }
            })?,
            found => found,
        };
        let first = &limits[0];
        let mut refusal = Refusal::from(REACH);
        refusal.component = Some(first.component);
        match (first.kind, offer) {
            (ends::LimitKind::Overlap, Some((fits, text))) => {
                refusal.message = overlap(&text);
                refusal.reached_from = first.others.clone();
                refusal.fits = Some(fits);
            }
            // No width passes: nothing to offer, and no number to write.
            (ends::LimitKind::Overlap, None) => {
                refusal.message = NO_ROOM.into();
                refusal.reached_from = first.others.clone();
            }
            (ends::LimitKind::Reach, offer) => {
                refusal.reached = first.reached;
                match offer {
                    Some((fits, text)) => {
                        refusal.fits = Some(fits);
                        refusal.clears = Some(text);
                    }
                    // Reducing the width would not help: the end fails at every width below
                    // this one, or this one is already under the least distance the bevel
                    // keeps.
                    None => {
                        refusal.message = no_width(width, 10. * f64::from(self.piece.tolerance))
                    }
                }
            }
        }
        Err(refusal)
    }
    /// The widest width the whole bevel takes, as [`below`] writes it. All on the construction
    /// alone: first one width that passes, found below twice the size of the piece as a
    /// refusal finds what it offers. A slide that no longer fits turns its end into a step that
    /// may take wider widths: when the next number up passes too, a bisection goes up from
    /// there. The whole bevel checks the widest one found and, when it refuses that, the first
    /// one, and searches below it as a refusal does when it refuses both. None when no width
    /// rounds.
    fn widest(&self) -> Option<f32> {
        let top = 2. * self.piece.scale;
        let limits = match self.built(top) {
            Ok(_) if self.attempt(top).is_ok() => return Some(top),
            Err(Failure::Limits(limits)) => limits,
            _ => Vec::new(),
        };
        let (first, text) = offer(&|w| self.built(w), top, &limits).ok()??;
        // One more in the last decimal the number shows.
        let decimals = text.split('.').nth(1).map_or(0, str::len);
        let unit = 10f64.powi(-(decimals as i32));
        let next: f32 = format!("{:.*}", decimals, f64::from(first) + unit)
            .parse()
            .unwrap_or(top);
        let mut low = first;
        if next < top && self.built(next).is_ok() {
            low = next;
            let mut high = top;
            for _ in 0..24 {
                let middle = (f64::from(low) + f64::from(high)) * 0.5;
                let candidate: f32 = below(middle as f32).parse().unwrap_or(0.);
                if candidate <= low {
                    break;
                }
                match self.built(candidate) {
                    Ok(_) => low = candidate,
                    Err(Failure::Slow(_)) => break,
                    Err(_) => high = middle as f32,
                }
            }
        }
        if low > first && self.attempt(low).is_ok() {
            return Some(low);
        }
        let more = match self.attempt(first) {
            Ok(_) => return Some(first),
            Err(Failure::Limits(more)) => more,
            Err(_) => Vec::new(),
        };
        offer(&|w| self.attempt(w), first, &more)
            .ok()?
            .map(|(w, _)| w)
    }
}
/// The refusal of a selection that reaches a vertex at `width` and at every width below it:
/// past `gap` (the least distance the bevel keeps between points), an end that closes at none,
/// and under it, a width too small for the piece.
fn no_width(width: f32, gap: f64) -> String {
    if f64::from(width) <= gap {
        SMALL.into()
    } else {
        NO_WIDTH.into()
    }
}
/// Why the strips stopped at one width.
enum Failure {
    /// Past the time limit.
    Slow(Refusal),
    /// For a reason no width changes.
    Refused(Refusal),
    /// Past these limits; the first one is the one the refusal tells.
    Limits(Vec<ends::Limit>),
}
/// The widest width below `width` that `attempt` rounds, as [`below`] writes it, and that
/// number: first the least width the `limits` let through, then, while another cause stops it,
/// the lesser of the two, up to four times; then a bisection, because a slide that no longer
/// fits turns its end into a step and the limits are not monotonic. None when no width passes.
fn offer<T>(
    attempt: &impl Fn(f32) -> Result<T, Failure>,
    width: f32,
    limits: &[ends::Limit],
) -> Result<Option<(f32, String)>, Refusal> {
    let least = |limits: &[ends::Limit], under: f32| {
        limits
            .iter()
            .filter_map(|l| l.fits)
            .filter(|f| f.is_finite() && *f > 0. && *f < f64::from(under))
            .reduce(f64::min)
    };
    let mut ceiling = width;
    let mut next = least(limits, width);
    for _ in 0..4 {
        let Some(fits) = next else {
            break;
        };
        let text = below(fits as f32);
        let candidate: f32 = text.parse().unwrap_or(0.);
        if !(candidate > 0. && candidate < ceiling) {
            break;
        }
        match attempt(candidate) {
            Ok(_) => return Ok(Some((candidate, text))),
            Err(Failure::Slow(refusal)) => return Err(refusal),
            Err(Failure::Refused(_)) => {
                ceiling = candidate;
                next = None;
            }
            Err(Failure::Limits(more)) => {
                ceiling = candidate;
                next = least(&more, candidate);
            }
        }
    }
    let (mut low, mut high) = (0f64, f64::from(ceiling));
    let mut best = None;
    let mut tried = None;
    for _ in 0..24 {
        let middle = (low + high) * 0.5;
        let text = below(middle as f32);
        let candidate: f32 = text.parse().unwrap_or(0.);
        if candidate <= 0. || tried == Some(candidate) {
            break;
        }
        tried = Some(candidate);
        match attempt(candidate) {
            Ok(_) => {
                best = Some((candidate, text));
                low = middle;
            }
            Err(Failure::Slow(refusal)) => return Err(refusal),
            Err(_) => high = middle,
        }
    }
    Ok(best)
}
/// The closing of either path: what no face uses any more goes, the edges are completed, and
/// the safety net checks the result. `owners` tells, for a face the strips made or redid, the
/// selected edge whose rounding did it.
fn close(
    mesh: &EditableMesh,
    selection: &Selection,
    mut data: MeshData,
    piece: &Piece,
    owners: &BTreeMap<Id, Id>,
) -> Result<Output, Refusal> {
    let Piece {
        loose_edges,
        protected_vertices,
        tolerance,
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
    let result = EditableMesh::new(data)?;
    if result
        .prepared()
        .incident_faces
        .iter()
        .any(|f| f.len() == 1)
    {
        return Err(Refusal::from(
            "A seleção não produziu uma junção fechada; a malha original foi preservada.",
        ));
    }
    if let Err(face) = checks::sound(mesh, &result, f64::from(*tolerance)) {
        let mut refusal = Refusal::from(JUNCTION);
        refusal.component = owners.get(&face).copied();
        return Err(refusal);
    }
    let new_faces = result
        .data()
        .faces
        .iter()
        .filter(|f| !old_faces.contains(&f.id))
        .map(|f| f.id)
        .collect::<Vec<_>>();
    Ok(Output {
        mesh: result,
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
    /// The diagonal of that box.
    scale: f32,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Primitive;
    use crate::geometry::{
        curve::{self, Curve, Fill, Plate, Point, Shape, Side},
        cuts,
        primitives::{self, Parameters},
    };
    use glam::{Mat4, Vec2};

    fn plate(points: &[(f32, f32)], thickness: f32) -> EditableMesh {
        filled(points, thickness, Fill::Single)
    }
    fn filled(points: &[(f32, f32)], thickness: f32, fill: Fill) -> EditableMesh {
        let curve = Curve {
            points: points
                .iter()
                .map(|&(x, y)| Point {
                    at: Vec2::new(x, y),
                    corner: true,
                })
                .collect(),
            closed: true,
            segments: 1,
            mirror: None,
        };
        let shape = Shape::Plate(Plate {
            thickness,
            side: Side::Center,
            smooth_walls: true,
            fill,
        });
        curve::build(&curve, &shape, Mat4::IDENTITY).unwrap().mesh
    }
    /// A unit cube with a block half as wide risen 0.25 from the middle of its top: the floor
    /// around the block is four faces, with a flat diagonal at each foot.
    fn risen_block() -> EditableMesh {
        let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
        let top = cube
            .data()
            .faces
            .iter()
            .find(|f| {
                f.corners
                    .iter()
                    .all(|c| cube.position(c.vertex).unwrap().y == 0.5)
            })
            .unwrap()
            .id;
        let selection = Selection {
            mode: Mode::Face,
            ids: vec![top],
            through: false,
        };
        crate::geometry::inset::apply(&cube, &selection, 50., Vec3::new(0., 0.25, 0.), false)
            .unwrap()
            .mesh
    }

    /// The safety net is for the clip: by strips, a fin or a face out of its plane would be a
    /// defect of the construction (desenho.md 5.3). Every edge alone and every pair at one
    /// vertex that goes to the strips, at widths from a sliver to past the room.
    #[test]
    fn the_strips_never_meet_the_safety_net() {
        let pieces = [
            primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap(),
            primitives::generate(Primitive::Cylinder, 16, Parameters::default()).unwrap(),
            plate(
                &[
                    (0., 0.),
                    (0.6, 0.),
                    (0.6, 0.2),
                    (0.2, 0.2),
                    (0.2, 0.6),
                    (0., 0.6),
                ],
                0.1,
            ),
            plate(&[(0., 0.), (1., 0.), (1., 0.9), (0.9, 1.), (0., 1.)], 0.2),
            plate(
                &[
                    (0.38, 0.2),
                    (0.7, 0.2),
                    (0.7, 0.8),
                    (0.38, 0.8),
                    (0.38, 0.7),
                    (0.6, 0.7),
                    (0.6, 0.3),
                    (0.38, 0.3),
                ],
                0.1,
            ),
            // Corners of 5.7° and 4.6°: folded edges the piece already has beside the faces
            // the strips redo.
            plate(&[(0., 0.), (1., 0.), (0., 0.1)], 0.1),
            plate(&[(0., 0.), (1., 0.), (0., 4.6f32.to_radians().tan())], 0.1),
            // Sectors: caps of quads with flat edges, a floor around a block, caps in rings and
            // a cube cut by a loop.
            primitives::generate(Primitive::Tube, 8, Parameters::default()).unwrap(),
            risen_block(),
            filled(
                &[(0., 0.), (1., 0.), (1., 0.9), (0.9, 1.), (0., 1.)],
                0.2,
                Fill::Rings { count: 2 },
            ),
            {
                let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
                let edge = edge_at(&cube, Vec3::new(-0.5, 0.5, 0.5), Vec3::splat(0.5));
                cuts::loop_cut(&cube, edge, 1, 0.).unwrap().output.mesh
            },
        ];
        let mut strips = 0;
        for mesh in &pieces {
            let edges: Vec<Id> = mesh.data().edges.iter().map(|e| e.id).collect();
            let mut selections: Vec<Vec<Id>> = edges.iter().map(|&e| vec![e]).collect();
            for (i, &a) in edges.iter().enumerate() {
                for &b in &edges[i + 1..] {
                    let [ea, eb] = [a, b].map(|e| mesh.edge(e).unwrap().vertices);
                    if ea.iter().any(|v| eb.contains(v)) {
                        selections.push(vec![a, b]);
                    }
                }
            }
            for ids in selections {
                let selection = Selection {
                    mode: Mode::Edge,
                    ids,
                    through: false,
                };
                let routed = ends::Analysis::new(mesh, &selection, 1)
                    .is_ok_and(|a| a.route == ends::Route::Strips);
                if !routed {
                    continue;
                }
                for width in [0.003, 0.03, 0.15, 0.5] {
                    for segments in [1, 4] {
                        strips += 1;
                        if let Err(refusal) =
                            apply_detailed(mesh, &selection, width, segments, None)
                        {
                            assert!(
                                refusal.message != JUNCTION && !refusal.message.contains("fechada"),
                                "{:?} at {width}/{segments}: {}",
                                selection.ids,
                                refusal.message
                            );
                        }
                    }
                }
            }
        }
        assert!(strips > 500, "{strips}");
    }

    fn edge_at(mesh: &EditableMesh, a: Vec3, b: Vec3) -> Id {
        let near = |v: Id, p: Vec3| mesh.position(v).unwrap().distance(p) < 1e-4;
        mesh.data()
            .edges
            .iter()
            .find(|e| {
                let [u, v] = e.vertices;
                (near(u, a) && near(v, b)) || (near(u, b) && near(v, a))
            })
            .map(|e| e.id)
            .expect("an edge there")
    }

    /// A sharp edge the piece already has, beside a face the bevel redoes, is no fin of the
    /// bevel's: a ramp with a tip of 8.5° rounds its other edges and corners by either path,
    /// and the acute plate its edge across from the 5.7° corner.
    #[test]
    fn a_blade_the_piece_had_is_no_fin() {
        let ramp = plate(&[(0., 0.), (1., 0.), (1., 0.15)], 1.);
        let v = Vec3::new;
        let routes = |mesh: &EditableMesh, mode: Mode, ids: Vec<Id>, width: f32| {
            for segments in [1, 3] {
                let selection = Selection {
                    mode,
                    ids: ids.clone(),
                    through: false,
                };
                let route = ends::Analysis::new(mesh, &selection, segments).map(|a| a.route);
                if let Err(refusal) = apply_detailed(mesh, &selection, width, segments, None) {
                    panic!(
                        "{ids:?} at {width}/{segments} ({route:?}): {}",
                        refusal.message
                    );
                }
            }
        };
        for ids in [
            vec![edge_at(&ramp, v(1., 0.15, -0.5), v(1., 0.15, 0.5))],
            vec![edge_at(&ramp, v(1., 0., -0.5), v(1., 0., 0.5))],
            vec![edge_at(&ramp, v(1., 0., 0.5), v(1., 0.15, 0.5))],
        ] {
            routes(&ramp, Mode::Edge, ids, 0.02);
        }
        let corner = ramp
            .data()
            .vertices
            .iter()
            .find(|p| Vec3::from(p.position).distance(v(1., 0., 0.5)) < 1e-4)
            .unwrap()
            .id;
        routes(&ramp, Mode::Vertex, vec![corner], 0.02);
        let acute = plate(&[(0., 0.), (1., 0.), (0., 0.1)], 0.1);
        let top = edge_at(&acute, v(0., 0.1, 0.05), v(0., 0., 0.05));
        for width in [0.001, 0.003, 0.01] {
            routes(&acute, Mode::Edge, vec![top], width);
        }
    }
    /// The width the rule of 45 % offers is tried before it is offered: passing, it is offered
    /// as checked; refused, the refusal is that width's own; out of time, the estimate stays,
    /// said as one.
    #[test]
    fn the_width_the_rule_of_45_offers_is_checked_unless_time_runs_out() {
        let slow = too_slow(PREVIEW_LIMIT);
        let estimate = || {
            let mut refusal = Refusal::from(
                "Largura excessiva: use no máximo 0,0636 unidade(s) nesta seleção para evitar \
                 sobreposição; outras quinas ainda podem limitar.",
            );
            refusal.component = Some(3);
            refusal
        };
        let passed = checked_offer(estimate(), 0.0636, "0.0636", Ok(()), &slow).unwrap();
        assert_eq!(passed.message, overlap("0.0636"));
        assert_eq!((passed.fits, passed.component), (Some(0.0636), Some(3)));
        let refused = checked_offer(
            estimate(),
            0.0636,
            "0.0636",
            Err(Refusal::from(NO_WIDTH_LINE)),
            &slow,
        )
        .unwrap_err();
        assert_eq!(refused.message, NO_WIDTH_LINE);
        let timed = checked_offer(
            estimate(),
            0.0636,
            "0.0636",
            Err(Refusal::from(slow.as_str())),
            &slow,
        )
        .unwrap();
        assert_eq!(timed.message, estimate().message);
        assert!(
            timed
                .message
                .ends_with("outras quinas ainda podem limitar.")
        );
        assert_eq!(timed.fits, None);
    }
    /// Before a refusal says no width passes, the widths each half the last are tried, down to
    /// the least distance the bevel keeps: the first that rounds is the one offered, and running
    /// out of time stops the search with that refusal.
    #[test]
    fn narrower_widths_are_tried_before_saying_none_passes() {
        let mut tried = Vec::new();
        let found = halving(0.08, 0.001, |w| {
            tried.push(w);
            Ok(w < 0.015)
        })
        .unwrap()
        .unwrap();
        assert_eq!(tried.len(), 3, "{tried:?}");
        assert!(tried.windows(2).all(|w| w[1] <= w[0] * 0.5), "{tried:?}");
        assert_eq!(found.0, tried[2]);
        assert!(found.0 < 0.015 && found.1.parse::<f32>().unwrap() == found.0);
        let mut tried = Vec::new();
        let none = halving(0.08, 0.001, |w| {
            tried.push(w);
            Ok(false)
        })
        .unwrap();
        assert_eq!(none, None);
        assert!(
            tried.iter().all(|w| *w > 0.001) && tried.len() == 6,
            "{tried:?}"
        );
        let slow = too_slow(PREVIEW_LIMIT);
        let mut tried = 0;
        let stopped = halving(0.08, 0.001, |_| {
            tried += 1;
            if tried == 2 {
                Err(Refusal::from(slow.as_str()))
            } else {
                Ok(false)
            }
        })
        .unwrap_err();
        assert_eq!((stopped.message, tried), (slow, 2));
    }
}
