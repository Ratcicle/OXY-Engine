//! Desdobrar: the selected faces opened as a paper box is, and what the editor tells of it.
use super::toolbar::Tool;
use crate::app::Editor;
use oxy_core::{
    document::Id,
    geometry::{ComponentId, EditableMesh, uv},
    painting::{PaintImage, mask::face_runs},
    studio::uv::SMALLER,
};
use std::collections::HashSet;

/// The step of the undo.
pub(crate) const STEP: &str = "Desdobrar UV";
/// What everything Desdobrar tells in the corner starts with.
const TOLD: &str = "Desdobrar: ";
/// How far the size of a face may be from that of the selection, and its painting be scaled in
/// any direction, as a fraction, and still be the same.
const SAME_SIZE: f64 = 0.02;
/// Up to how many percent of difference the size is told as the same, and from how many percent
/// smaller the note is a warning.
const SAME_PERCENT: u32 = 2;
const WARN_PERCENT: u32 = 15;

/// What a Desdobrar did, for the note, the warning and the line of the Console. "Size" is the
/// pixels of the texture for each unit of the piece laid flat, of the selected faces.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Outcome {
    angle: u8,
    /// How many faces were selected.
    faces: usize,
    /// The islands those faces form among themselves, before and after.
    islands: [usize; 2],
    /// Every two of them are together after as they were before.
    same_islands: bool,
    /// The size before and after; none for faces without area on the texture or on the piece.
    size: [Option<f32>; 2],
    /// Mover a pintura junto asked for the size of before, and it did not fit.
    shrunk: bool,
    /// With Mover a pintura junto, some face showed more than one colour before.
    painted: bool,
    /// With Mover a pintura junto, the faces whose painting was stretched, in some direction.
    stretched: usize,
    /// Every one of those was at another size than the selection: none was only wider or taller
    /// on the texture than it is on the piece.
    other_size: bool,
}

/// What the corner of the window shows.
#[derive(Clone, Debug, PartialEq)]
enum Told {
    Note(String),
    Warning(String),
}

/// `one` for a count of one, `many` for any other.
fn agree<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 { one } else { many }
}

impl Outcome {
    /// "159 ilhas viraram 35", "1 ilha virou 6" or "continuam 10 ilhas".
    fn counts(&self) -> String {
        let [before, after] = self.islands;
        let islands = agree(before, "ilha", "ilhas");
        if before == after {
            format!(
                "{} {before} {islands}",
                agree(before, "continua", "continuam")
            )
        } else {
            format!(
                "{before} {islands} {} {after}",
                agree(before, "virou", "viraram")
            )
        }
    }
    /// Why the faces are together as they were.
    fn none_joined(&self) -> String {
        if self.faces == 1 {
            "nenhuma face se juntou; só uma está selecionada.".to_owned()
        } else {
            format!(
                "nenhuma face se juntou; as vizinhas dobram mais que {}°.",
                self.angle
            )
        }
    }
    /// How much the size changed, in whole percent, and whether it fell; none without a size
    /// before and after.
    fn change(&self) -> Option<(u32, bool)> {
        let [before, after] = self.size;
        let ratio = f64::from(after?) / f64::from(before?);
        Some((((ratio - 1.).abs() * 100.).round() as u32, ratio < 1.))
    }
    /// The note or the warning: the first of the cases that holds.
    fn told(&self) -> Told {
        let counts = self.counts();
        let change = self.change();
        let smaller = agree(self.islands[1], "menor", "menores");
        if self.shrunk {
            let percent = change.map_or(1, |(percent, _)| percent.max(1));
            let fitted = agree(self.islands[1], "cabia", "cabiam");
            return Told::Warning(format!(
                "Desdobrar: {counts}, mas {percent}% {smaller}, porque no tamanho de hoje não \
                 {fitted}{}. Ctrl+Z desfaz.",
                if self.painted {
                    "; a pintura foi esticada junto"
                } else {
                    ""
                }
            ));
        }
        if let Some((percent @ WARN_PERCENT.., true)) = change {
            return Told::Warning(format!(
                "Desdobrar: {counts}, mas {percent}% {smaller}: menos pixels para pintar. Um \
                 ângulo menor ou uma textura maior devolve o tamanho."
            ));
        }
        if self.stretched > 0 {
            let faces = self.stretched;
            let which = match (faces, self.other_size) {
                (1, true) => "face que estava noutro tamanho teve",
                (_, true) => "faces que estavam noutro tamanho tiveram",
                (1, false) => "face teve",
                (_, false) => "faces tiveram",
            };
            return Told::Warning(format!(
                "Desdobrar: {counts}, no mesmo tamanho, mas {faces} {which} a pintura esticada: \
                 confira na textura."
            ));
        }
        if self.same_islands {
            return Told::Note(format!("Desdobrar: {}", self.none_joined()));
        }
        Told::Note(match change {
            None => format!("Desdobrar: {counts}."),
            Some((0..=SAME_PERCENT, _)) => format!("Desdobrar: {counts}, no mesmo tamanho."),
            Some((percent, true)) => format!("Desdobrar: {counts}, {percent}% {smaller}."),
            Some((percent, false)) => format!(
                "Desdobrar: {counts}, {percent}% {}.",
                agree(self.islands[1], "maior", "maiores")
            ),
        })
    }
    /// The line of the Console, with the numbers, for the piece `name`.
    fn numbers(&self, name: &str) -> String {
        let [before, after] = self.size;
        let same = before.map(shown) == after.map(shown);
        let size = after.map_or(String::new(), |after| {
            // With nothing joined, the size of before is told only when it changed.
            let was = before
                .filter(|_| !(self.same_islands && same))
                .map_or(String::new(), |before| {
                    format!(" (antes, {})", shown(before))
                });
            let after = shown(after);
            let pixels = if after == "1" { "pixel" } else { "pixels" };
            format!(", a {after} {pixels} por unidade da peça{was}")
        });
        if self.same_islands {
            let count = self.islands[1];
            format!(
                "Desdobrar em {name}: {} {count} {}{size}.",
                self.none_joined(),
                agree(count, "ilha", "ilhas")
            )
        } else {
            format!("Desdobrar em {name}: {}{size}.", self.counts())
        }
    }
}

/// A size as the Console writes it: whole, and with two decimals when that would be zero.
fn shown(size: f32) -> String {
    if size < 0.5 {
        format!("{size:.2}").replace('.', ",")
    } else {
        format!("{size:.0}")
    }
}

/// The faces of `faces` that show more than one colour of `image`: a face of one colour looks the
/// same however it is stretched.
fn painted_faces(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image: &PaintImage,
) -> HashSet<ComponentId> {
    let wanted: HashSet<ComponentId> = faces.iter().copied().collect();
    face_runs(mesh, [image.width, image.height])
        .unwrap_or_default()
        .into_iter()
        .filter(|(face, _)| wanted.contains(face))
        .filter(|(_, runs)| {
            let mut colors = runs
                .iter()
                .flat_map(|run| (run.first..=run.last).map(|x| image.pixel(x, run.y)));
            let first = colors.next();
            colors.any(|color| Some(color) != first)
        })
        .map(|(face, _)| face)
        .collect()
}

/// How many of the faces of `painted` have their painting stretched when `before`, with its
/// faces at the size `today`, becomes `after`, and whether every one of them was at another size.
fn stretched_faces(
    [before, after]: [&EditableMesh; 2],
    painted: &HashSet<ComponentId>,
    size: [u32; 2],
    today: f32,
) -> (usize, bool) {
    let painted: Vec<ComponentId> = painted.iter().copied().collect();
    let other = |ratio: f64| (ratio - 1.).abs() > SAME_SIZE;
    let resized: HashSet<ComponentId> = uv::laid_densities(before, &painted, size)
        .into_iter()
        .filter(|(_, density)| other(density / f64::from(today)))
        .map(|(face, _)| face)
        .collect();
    let reshaped = uv::stretches(before, after, &painted, size)
        .into_iter()
        .filter(|(face, scales)| !resized.contains(face) && scales.iter().any(|s| other(*s)))
        .count();
    (resized.len() + reshaped, reshaped == 0)
}

impl Editor {
    /// Desdobrar: the selected faces go to free room of the texture, flat, and the neighbours
    /// that bend up to Dobra até stay joined. With Mover a pintura junto they keep the size
    /// they have, or the largest below it that fits; without it, the size is Auto UV's. The
    /// corner of the window and the Console tell the result, also when nothing changed.
    pub(super) fn uv_unfold(&mut self) {
        if let Some(why) = self.uv_refusal(Tool::Unfold) {
            self.warn(why);
            return;
        }
        // What the last one told is not of this one, nor is what it was refused with.
        self.retire_unfold_notices();
        if let Some(why) = self.studio.uv.unfold_refused.take() {
            self.retire_notices(&why);
        }
        let angle = self.unfold_angle();
        let carry = self.studio.uv.checks.carry;
        let painted = if carry {
            self.uv_painted_faces()
        } else {
            HashSet::new()
        };
        let mut outcome = None;
        let mut smaller = false;
        let done = self.uv_try_edit(STEP, |mesh, selected, size| {
            let faces = &selected.faces;
            let before = uv::laid_density(mesh, faces, size);
            let degrees = f64::from(angle);
            let today = before.filter(|_| carry);
            let layout = match today {
                Some(today) => uv::unfold_layout_within(mesh, faces, size, today, degrees, &[])?,
                None => uv::unfold_layout(mesh, faces, size, None, degrees, &[])?,
            }
            .layout;
            let reduced = layout.wanted.is_some_and(|wanted| layout.density < wanted);
            // Faces put back where they were, to the rounding of a measured size: no step.
            let moved = !uv::same_places(mesh, &layout.mesh);
            let after = if moved { layout.mesh } else { mesh.clone() };
            let was = uv::islands_among(mesh, faces);
            let is = uv::islands_among(&after, faces);
            let (stretched, other_size) = match today.filter(|_| moved) {
                Some(today) => stretched_faces([mesh, &after], &painted, size, today),
                None => (0, true),
            };
            smaller = today.is_none() && reduced;
            outcome = Some(Outcome {
                angle,
                faces: faces.len(),
                islands: [was.len(), is.len()],
                same_islands: was == is,
                size: [before, uv::laid_density(&after, faces, size)],
                shrunk: today.is_some() && reduced && moved,
                painted: !painted.is_empty(),
                stretched,
                other_size,
            });
            Ok(after)
        });
        let done = match done {
            Ok(done) => done,
            // By the layout or by what it moves.
            Err(why) => {
                self.warn(why.clone());
                self.studio.uv.unfold_refused = Some(why);
                return;
            }
        };
        let Some(outcome) = outcome else {
            return;
        };
        match outcome.told() {
            Told::Note(text) => self.inform(text),
            Told::Warning(text) => self.warn(text),
        }
        let piece: Option<Id> = self.selected.clone();
        let name = piece
            .and_then(|piece| Some(self.scene().entity(&piece)?.name.clone()))
            .unwrap_or_default();
        self.log(outcome.numbers(&name));
        if done && smaller {
            self.log(SMALLER);
        }
    }
    /// Takes off the screen what the last Desdobrar told: it was made again, or undone.
    pub(crate) fn retire_unfold_notices(&mut self) {
        self.retire_notices(TOLD);
    }
    /// The selected faces whose painting a stretch would change.
    fn uv_painted_faces(&mut self) -> HashSet<ComponentId> {
        let (Ok(mesh), Some((texture, _))) = (self.model_source(), self.uv_image()) else {
            return HashSet::new();
        };
        let selected = self.uv_selected(&mesh);
        let image = self.state.images.get(&texture);
        image.map_or_else(HashSet::new, |image| {
            painted_faces(&mesh, &selected.faces, image)
        })
    }
}

#[cfg(test)]
mod tests;
