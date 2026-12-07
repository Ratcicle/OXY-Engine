//! Desdobrar: the selected faces opened as a paper box is, and what the editor tells of it.
use super::toolbar::Tool;
use crate::app::Editor;
use oxy_core::{
    document::Id,
    geometry::{ComponentId, EditableMesh, uv},
    painting::{PaintImage, mask::face_runs},
    studio::uv::SMALLER,
};

/// The step of the undo.
const STEP: &str = "Desdobrar UV";
/// How far the size of a face may be from that of the selection, as a fraction of it, and still
/// be the same.
const SAME_SIZE: f64 = 0.02;
/// Up to how many percent of difference the size is told as the same, and from how many percent
/// smaller the note is a warning.
const SAME_PERCENT: u32 = 2;
const WARN_PERCENT: u32 = 15;

/// What a Desdobrar did, for the note, the warning and the line of the Console. "Size" is the
/// pixels of the texture for each unit of the piece, of the selected faces.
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
    /// With Mover a pintura junto, the faces that were at another size and whose painting was
    /// stretched.
    stretched: usize,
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
                 {fitted}; a pintura foi esticada junto. Ctrl+Z desfaz."
            ));
        }
        if let Some((percent @ WARN_PERCENT.., true)) = change {
            return Told::Warning(format!(
                "Desdobrar: {counts}, mas {percent}% {smaller}: menos pixels para pintar. Um \
                 ângulo menor ou uma textura maior devolve o tamanho."
            ));
        }
        match self.stretched {
            0 => {}
            1 => {
                return Told::Warning(format!(
                    "Desdobrar: {counts}, no mesmo tamanho, mas 1 face que estava noutro tamanho \
                     teve a pintura esticada: confira na textura."
                ));
            }
            faces => {
                return Told::Warning(format!(
                    "Desdobrar: {counts}, no mesmo tamanho, mas {faces} faces que estavam noutro \
                     tamanho tiveram a pintura esticada: confira na textura."
                ));
            }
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

/// The faces of `faces` whose size on `image` is not `today`, and that show more than one colour
/// there: at another size, their painting is stretched. A face of one colour looks the same at
/// any size.
fn odd_painted_faces(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    image: &PaintImage,
    today: f32,
) -> usize {
    let size = [image.width, image.height];
    let odd: std::collections::HashSet<ComponentId> = uv::texel_densities(mesh, faces, size)
        .into_iter()
        .filter(|(_, density)| (density / f64::from(today) - 1.).abs() > SAME_SIZE)
        .map(|(face, _)| face)
        .collect();
    if odd.is_empty() {
        return 0;
    }
    face_runs(mesh, size)
        .unwrap_or_default()
        .into_iter()
        .filter(|(face, _)| odd.contains(face))
        .filter(|(_, runs)| {
            let mut colors = runs
                .iter()
                .flat_map(|run| (run.first..=run.last).map(|x| image.pixel(x, run.y)));
            let first = colors.next();
            colors.any(|color| Some(color) != first)
        })
        .count()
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
        // What the last one told is not of this one.
        self.retire_notices("Desdobrar: ");
        let angle = self.unfold_angle();
        let carry = self.studio.uv.checks.carry;
        let odd = if carry { self.uv_odd_faces() } else { 0 };
        let mut outcome = None;
        let mut smaller = false;
        let mut moved = false;
        let done = self.uv_edit(STEP, |mesh, selected, size| {
            let faces = &selected.faces;
            let before = uv::texel_density(mesh, faces, size);
            let degrees = f64::from(angle);
            let today = before.filter(|_| carry);
            let layout = match today {
                Some(today) => uv::unfold_layout_within(mesh, faces, size, today, degrees, &[])?,
                None => uv::unfold_layout(mesh, faces, size, None, degrees, &[])?,
            }
            .layout;
            let reduced = layout.wanted.is_some_and(|wanted| layout.density < wanted);
            // Faces put back where they were, to the rounding of a measured size: no step.
            moved = !uv::same_places(mesh, &layout.mesh);
            let after = if moved { layout.mesh } else { mesh.clone() };
            let was = uv::islands_among(mesh, faces);
            let is = uv::islands_among(&after, faces);
            smaller = today.is_none() && reduced;
            outcome = Some(Outcome {
                angle,
                faces: faces.len(),
                islands: [was.len(), is.len()],
                same_islands: was == is,
                size: [before, uv::texel_density(&after, faces, size)],
                shrunk: today.is_some() && reduced && moved,
                stretched: if moved { odd } else { 0 },
            });
            Ok(after)
        });
        // Refused, by the layout or by what it moves: already told.
        let Some(outcome) = outcome.filter(|_| done || !moved) else {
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
    /// How many of the selected faces are painted at another size than the selection.
    fn uv_odd_faces(&mut self) -> usize {
        let (Ok(mesh), Some((texture, size))) = (self.model_source(), self.uv_image()) else {
            return 0;
        };
        let selected = self.uv_selected(&mesh);
        let today = uv::texel_density(&mesh, &selected.faces, size);
        let (Some(today), Some(image)) = (today, self.state.images.get(&texture)) else {
            return 0;
        };
        odd_painted_faces(&mesh, &selected.faces, image, today)
    }
}

#[cfg(test)]
mod tests;
