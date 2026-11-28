//! Edição proporcional: O and its toast, the split button and its options, an explicit radius
//! of 0,3 m, a vertex dragged on a grid taking its neighbours along by their weights, the wheel
//! changing the radius in the middle of the drag, [ and ] after it, a loose "Lasca" 0,1 m above
//! the centre vertex staying put with "Só a parte ligada", rotate and scale on the neighbours, a
//! release with an error keeping the last valid position, the undo titles unchanged, the card's
//! rows and note, the muted button in Object mode, the Malha menu entry and, on a thickened
//! plate seen from a ready orthographic view, front and back vertices moving together.
use super::*;
use crate::studio::StudioTab;
use oxy_core::geometry::{
    EditableMesh,
    join::{self, Part, UvPlace},
    primitives::Parameters,
    proportional::Falloff,
    selection::Selection,
    solidify,
};

/// The grid of the flow and the loose cube joined into it, and the second piece, a thickened
/// plate.
const PLATE: &str = "Chapa";
const NEIGHBOUR: &str = "Vizinha";
/// The centre vertex of the grid, and a vertex of the edge of the thickened plate.
const CENTRE: [f32; 3] = [0., 0., 0.];
const RIM: [f32; 3] = [0.5, 0., 0.];
/// The thickness of the second piece: its back vertices are this far under the front ones.
const THICKNESS: f32 = 0.05;
const OPTIONS: &str = "Opções da edição proporcional";
const RING: &str = "Anel da edição proporcional";
const CONNECTED: &str = "Só a parte ligada";
const KEPT_LAST: &str = "A posição final cruzaria uma face; ficou a última posição válida.";
/// Positions are compared to this, in metres.
const CLOSE: f32 = 1e-4;

/// A 1 m plate of 8 by 8 quads, its vertices 0,125 m apart.
fn grid() -> EditableMesh {
    let parameters = Parameters {
        plane_divisions: [8, 8],
        ..Parameters::default()
    };
    geometry::primitives::generate(Primitive::Plane, 8, parameters).unwrap()
}
/// The grid with the Lasca: a 0,2 m cube whose bottom is 0,1 m above the centre vertex, joined
/// into the same mesh but not by any edge.
fn plate_with_chip() -> EditableMesh {
    let chip = geometry::primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
    let placement = glam::Mat4::from_translation(glam::Vec3::new(0., 0.2, 0.))
        * glam::Mat4::from_scale(glam::Vec3::splat(0.2));
    join::apply(
        &grid(),
        UvPlace::SAME,
        &[Part {
            mesh: &chip,
            placement,
            uv: UvPlace::SAME,
        }],
    )
    .unwrap()
}
/// The grid thickened 0,05 m: the copy under it and a wall around, an outline with depth.
fn slab() -> EditableMesh {
    let all = Selection {
        mode: Mode::Object,
        ids: Vec::new(),
        through: false,
    };
    solidify::apply(&grid(), &all, THICKNESS).unwrap().mesh
}
fn positions(mesh: &EditableMesh) -> Vec<(u32, glam::Vec3)> {
    mesh.data()
        .vertices
        .iter()
        .map(|v| (v.id, glam::Vec3::from(v.position)))
        .collect()
}
fn vertex_at(mesh: &EditableMesh, at: glam::Vec3) -> Result<u32, String> {
    positions(mesh)
        .into_iter()
        .find(|(_, p)| p.distance(at) < CLOSE)
        .map(|(id, _)| id)
        .ok_or_else(|| format!("Nenhum vértice em {at}"))
}
fn position(mesh: &EditableMesh, id: u32) -> Result<glam::Vec3, String> {
    mesh.position(id)
        .ok_or_else(|| format!("O vértice {id} sumiu"))
}
/// Vertices of the Lasca: everything above the grid.
fn chip_vertices(mesh: &EditableMesh) -> Vec<u32> {
    positions(mesh)
        .into_iter()
        .filter(|(_, p)| p.y > 0.09)
        .map(|(id, _)| id)
        .collect()
}

impl NativeQa {
    fn prop_mesh(&self, name: &str) -> Result<EditableMesh, String> {
        self.piece(name)?
            .mesh
            .clone()
            .ok_or_else(|| format!("{name} deveria ser uma malha"))
    }
    fn prop_ring(&self) -> bool {
        self.editor.qa_icon_rect(RING).is_some()
    }
    fn prop_before(&self) -> Result<&EditableMesh, String> {
        self.mesh_before
            .as_ref()
            .ok_or("Nenhuma malha guardada antes da operação".into())
    }
    /// One step of the undo since the mark, named `title`, with nothing in preview.
    fn prop_committed(&self, title: &str) -> Result<(), String> {
        let (undo, pending, label) = self.editor.qa_history();
        ensure(
            !self.editor.qa_mesh_info().2 && !pending,
            "Não deveria sobrar prévia nem passo pendente",
        )?;
        ensure(
            undo == self.undo_mark + 1,
            &format!(
                "Esperado um passo de desfazer desde a marca {}: há {undo}",
                self.undo_mark
            ),
        )?;
        ensure(
            label.as_deref() == Some(title),
            &format!(
                "O passo deveria se chamar {title}, não {label:?} (desfazer {undo}, marca {})",
                self.undo_mark
            ),
        )
    }
    /// Every vertex taken along moved `delta` times its weight, the seed `delta` itself, and
    /// every other vertex stayed where it was. Answers how many moved and the weights.
    fn prop_moved_by_weight(
        &self,
        seed: u32,
        delta: glam::Vec3,
    ) -> Result<(usize, Vec<(u32, f32)>), String> {
        let before = self.prop_before()?;
        let now = self.prop_mesh(PLATE)?;
        let weights = self
            .editor
            .qa_proportional()
            .weights
            .ok_or("A prévia deveria ter pesos")?;
        ensure(
            (position(&now, seed)? - position(before, seed)? - delta).length() < CLOSE,
            "O vértice arrastado deveria ir junto com a alça inteira",
        )?;
        for (id, p) in positions(before) {
            let moved = position(&now, id)? - p;
            let expected = if id == seed {
                delta
            } else {
                weights
                    .iter()
                    .find(|(w, _)| *w == id)
                    .map_or(glam::Vec3::ZERO, |(_, weight)| delta * *weight)
            };
            ensure(
                (moved - expected).length() < CLOSE,
                &format!("O vértice em {p} andou {moved}, esperado {expected} pelo peso"),
            )?;
        }
        Ok((weights.len(), weights))
    }
    /// How many vertices of the plate moved since the mark.
    fn prop_moved_count(&self) -> Result<usize, String> {
        let before = self.prop_before()?;
        let now = self.prop_mesh(PLATE)?;
        let mut count = 0;
        for (id, p) in positions(before) {
            if position(&now, id)?.distance(p) > CLOSE {
                count += 1;
            }
        }
        Ok(count)
    }
    fn prop_neighbour_untouched(&self) -> Result<(), String> {
        let now = self.prop_mesh(NEIGHBOUR)?;
        ensure(
            positions(&now) == positions(&slab()),
            "A Vizinha, outra peça, nunca se move",
        )
    }
    fn prop_chip_moved(&self) -> Result<bool, String> {
        let before = self.prop_before()?;
        let now = self.prop_mesh(PLATE)?;
        for id in chip_vertices(before) {
            if position(&now, id)?.distance(position(before, id)?) > CLOSE {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// The seed of the grid flow: the centre vertex, selected alone.
    fn prop_seed(&self) -> Result<u32, String> {
        let ids = &self.editor.mesh_components().ids;
        ensure(
            ids.len() == 1 && self.editor.mesh_components().mode == Mode::Vertex,
            &format!("Esperado um vértice selecionado, há {ids:?}"),
        )?;
        Ok(ids[0])
    }
    fn prop_card(&self, title: &str, radius: &str) -> Result<(), String> {
        let heading = format!("Última operação · {title}");
        ensure(
            self.studio_shown(&heading),
            &format!("O cartão deveria dizer {heading}"),
        )?;
        // "Suave", the shape's name, still fits beside its larger glyphs.
        for text in [
            "Proporcional",
            "Ligada",
            "Raio",
            "Forma",
            "Suave",
            CONNECTED,
        ] {
            ensure(
                self.studio_shown(text),
                &format!("O cartão deveria ter a linha {text}"),
            )?;
        }
        let note = format!("Proporcional · raio {radius} · moveu também ");
        ensure(
            self.studio_shows(&note),
            &format!("O cartão deveria anotar: {note}…"),
        )
    }
    pub(super) fn check_studio_proportional(&mut self, label: &str) -> Result<(), String> {
        let probe = self.editor.qa_proportional();
        match label {
            "est_prop_mark" => {
                self.undo_mark = self.editor.qa_history().0;
                self.mesh_before = Some(self.studio_mesh()?.clone());
                Ok(())
            }
            "est_prop_start" => {
                ensure(
                    self.editor.studio.tab == StudioTab::Model,
                    "A Modelagem deveria estar aberta",
                )?;
                self.prop_seed()?;
                ensure(
                    !probe.on && !self.prop_ring(),
                    "Desligada, a edição proporcional não desenha anel",
                )?;
                ensure(
                    !self.studio_shows("Proporcional ·"),
                    "Desligada, a linha de status não fala da edição proporcional",
                )?;
                let switch = self
                    .editor
                    .qa_icon_rect("Proporcional")
                    .ok_or("O botão Proporcional não está na barra")?;
                let arrow = self
                    .editor
                    .qa_icon_rect(OPTIONS)
                    .ok_or("A seta das opções não está ao lado do botão")?;
                ensure(
                    (arrow.left() - switch.right()).abs() < 1.
                        && (arrow.center().y - switch.center().y).abs() < 1.,
                    "A seta das opções deveria colar no botão, como um botão dividido",
                )
            }
            "est_prop_on" => {
                ensure(probe.on, "O deveria ligar a edição proporcional")?;
                ensure(
                    self.studio_shows("Edição proporcional ligada · raio 0,25 m"),
                    "O aviso deveria dizer: Edição proporcional ligada · raio 0,25 m",
                )?;
                // A quarter of the largest side of the 1 m plate, worked out, not chosen.
                ensure(
                    probe.radius == Some(0.25) && !probe.explicit,
                    &format!("O raio automático deveria ser 0,25 m: {:?}", probe.radius),
                )?;
                ensure(self.prop_ring(), "O anel do raio deveria aparecer")?;
                let weights = probe.weights.ok_or("A seleção deveria ter pesos")?;
                let status = format!(
                    "Proporcional · raio 0,25 m · {} pontos no raio",
                    weights.len()
                );
                ensure(
                    !weights.is_empty() && self.studio_shows(&status),
                    &format!("A linha de status deveria dizer: {status}"),
                )?;
                let mesh = self.studio_mesh()?;
                let chip = chip_vertices(mesh);
                ensure(
                    weights.iter().all(|(id, _)| !chip.contains(id)),
                    "Com Só a parte ligada, a Lasca solta não entra no raio",
                )
            }
            "est_prop_popover" => {
                for text in [
                    "Edição proporcional",
                    "Raio",
                    "Forma",
                    "Suave",
                    "Redonda",
                    "Pontuda",
                    CONNECTED,
                    "automático",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("As opções deveriam mostrar {text}"),
                    )?;
                }
                // The two keys stay together on one line (no-break spaces between them).
                ensure(
                    self.studio_shows(
                        "Ao arrastar, a roda do mouse muda o raio; fora do arrasto, [\u{a0}e\u{a0}].",
                    ),
                    "As opções deveriam ensinar a roda e os colchetes",
                )?;
                // As narrow as the board's popover: the hint wraps, the shapes share the width.
                let span = |text: &str| {
                    self.surface
                        .texts
                        .iter()
                        .filter(|t| t.text.starts_with(text))
                        .map(|t| t.rect)
                        .reduce(|a, b| a.union(b))
                };
                let title = self
                    .surface
                    .texts
                    .iter()
                    .find(|t| t.text == "Edição proporcional")
                    .map(|t| t.rect)
                    .ok_or("Título das opções ausente")?;
                let hint = span("Ao arrastar").ok_or("Dica das opções ausente")?;
                let shape = span("Pontuda").ok_or("Forma Pontuda ausente")?;
                ensure(
                    hint.right() - title.left() <= 330. && shape.right() - title.left() <= 330.,
                    &format!(
                        "As opções deveriam ter no máximo 320 pt de largura: dica até {}, forma até {}, desde {}",
                        hint.right(),
                        shape.right(),
                        title.left()
                    ),
                )
            }
            "est_prop_radius" => {
                ensure(
                    probe.radius.is_some_and(|r| (r - 0.3).abs() < 1e-6) && probe.explicit,
                    &format!("O raio escolhido deveria ser 0,3 m: {:?}", probe.radius),
                )?;
                let weights = probe.weights.ok_or("A seleção deveria ter pesos")?;
                let status = format!(
                    "Proporcional · raio 0,30 m · {} pontos no raio",
                    weights.len()
                );
                ensure(
                    self.studio_shows(&status),
                    &format!("A linha de status deveria dizer: {status}"),
                )
            }
            "est_prop_closed" => ensure(
                !self.studio_shown("Pontuda"),
                "As opções deveriam fechar pela seta",
            ),
            "est_prop_partial" => {
                ensure(
                    probe.previewing && probe.dragging && probe.error.is_none(),
                    &format!(
                        "O arrasto proporcional deveria estar em prévia: prévia {}, arrasto {}, {:?}",
                        probe.previewing, probe.dragging, probe.error
                    ),
                )?;
                let seed = self.prop_seed()?;
                let before = self.prop_before()?.clone();
                let now = self.prop_mesh(PLATE)?;
                let delta = position(&now, seed)? - position(&before, seed)?;
                ensure(
                    delta.x > 0.02 && delta.y.abs() < CLOSE && delta.z.abs() < CLOSE,
                    &format!("A alça X deveria mover o vértice ao longo de X: {delta}"),
                )?;
                let (_, weights) = self.prop_moved_by_weight(seed, delta)?;
                ensure(
                    weights.iter().any(|(_, w)| *w > 0.05 && *w < 0.95),
                    "Algum vizinho deveria andar só uma parte do caminho",
                )?;
                // The straight-line distance, in world metres, gives the weight.
                let side = vertex_at(&before, glam::Vec3::new(0.125, 0., 0.))?;
                let weight = weights
                    .iter()
                    .find(|(id, _)| *id == side)
                    .map(|(_, w)| *w)
                    .ok_or("O vizinho a 0,125 m deveria acompanhar")?;
                let expected = Falloff::Smooth.weight(0.125 / 0.3);
                ensure(
                    (weight - expected).abs() < 1e-4,
                    &format!("O vizinho a 0,125 m deveria pesar {expected}, pesa {weight}"),
                )?;
                ensure(!self.prop_chip_moved()?, "A Lasca solta não se move")?;
                self.prop_neighbour_untouched()?;
                ensure(self.prop_ring(), "O anel acompanha o arrasto")?;
                ensure(
                    self.studio_shows(
                        "pontos acompanham · roda do mouse muda o raio · Esc cancela",
                    ),
                    "A linha de status deveria ensinar a roda durante o arrasto",
                )?;
                self.mesh_after = Some(now);
                Ok(())
            }
            "est_prop_wheel" => {
                let radius = probe.radius.ok_or("Sem raio")?;
                ensure(
                    (radius - 0.3 * 1.2 * 1.2).abs() < 1e-5 && probe.dragging,
                    &format!("Dois passos da roda: 0,432 m, ainda arrastando; é {radius}"),
                )?;
                let seed = self.prop_seed()?;
                let before = self.prop_before()?.clone();
                let now = self.prop_mesh(PLATE)?;
                let delta = position(&now, seed)? - position(&before, seed)?;
                let (count, _) = self.prop_moved_by_weight(seed, delta)?;
                let earlier = self.mesh_after.as_ref().ok_or("Sem prévia anterior")?;
                ensure(
                    positions(earlier) != positions(&now),
                    "A prévia deveria mudar com o raio, no mesmo arrasto",
                )?;
                let before_count = earlier
                    .data()
                    .vertices
                    .iter()
                    .filter(|v| {
                        position(&before, v.id)
                            .is_ok_and(|p| p.distance(glam::Vec3::from(v.position)) > CLOSE)
                    })
                    .count();
                ensure(
                    count + 1 > before_count,
                    &format!("O raio maior leva mais pontos: {count} contra {before_count}"),
                )?;
                ensure(
                    self.studio_shown("Aplicar"),
                    "O cartão em prévia deveria ter Aplicar",
                )?;
                self.studio_panel_fits()
            }
            "est_prop_released" => {
                self.prop_committed("Mover componentes")?;
                self.prop_card("Mover componentes", "0,43 m")?;
                let moved = self.prop_moved_count()? - 1;
                let note = format!("moveu também {moved} pontos");
                ensure(
                    self.studio_shows(&note),
                    &format!("O cartão deveria dizer: {note}"),
                )?;
                ensure(!self.prop_chip_moved()?, "A Lasca solta não se move")?;
                self.studio_panel_fits()?;
                self.mesh_after = Some(self.prop_mesh(PLATE)?);
                Ok(())
            }
            "est_prop_bracket" => {
                // ] right after the move adjusts it, as its card would: still one step.
                self.prop_committed("Mover componentes")?;
                self.prop_card("Mover componentes", "0,52 m")?;
                let after = self.mesh_after.as_ref().ok_or("Sem movimento anterior")?;
                ensure(
                    positions(after) != positions(&self.prop_mesh(PLATE)?),
                    "O ] deveria refazer o movimento com o raio maior",
                )?;
                ensure(
                    probe.radius.is_some_and(|r| (r - 0.5184).abs() < 1e-3),
                    &format!("O raio da sessão deveria ir a 0,52 m: {:?}", probe.radius),
                )
            }
            "est_prop_island" => {
                self.prop_committed("Mover componentes")?;
                ensure(
                    self.prop_chip_moved()?,
                    "Sem Só a parte ligada, a Lasca perto do vértice vai junto",
                )?;
                ensure(
                    !probe.connected && self.studio_shown("Desligado"),
                    "O cartão deveria mostrar Só a parte ligada desligado",
                )?;
                self.prop_neighbour_untouched()
            }
            "est_prop_behind" => {
                // The Lasca's far corners are behind it: their dots show faintly.
                ensure(
                    probe.behind > 0 && probe.seen > 0,
                    &format!(
                        "Deveria haver pontos à vista e atrás da peça: {} e {}",
                        probe.seen, probe.behind
                    ),
                )
            }
            "est_prop_undone" => {
                let (undo, ..) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark
                        && positions(&self.prop_mesh(PLATE)?) == positions(self.prop_before()?),
                    "Ctrl+Z deveria devolver cada vértice",
                )
            }
            "est_prop_redone" => {
                self.prop_committed("Mover componentes")?;
                ensure(
                    self.prop_chip_moved()?,
                    "Ctrl+Y deveria refazer o movimento",
                )
            }
            "est_prop_cancelled" => {
                let (undo, pending, _) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark
                        && !pending
                        && !self.editor.qa_mesh_info().2
                        && positions(&self.prop_mesh(PLATE)?) == positions(self.prop_before()?),
                    "Esc no meio do giro deveria deixar a malha e o desfazer como estavam",
                )
            }
            "est_prop_rotated" => {
                self.prop_committed("Girar componentes")?;
                let seed = self.prop_seed()?;
                let before = self.prop_before()?.clone();
                let now = self.prop_mesh(PLATE)?;
                let centre = position(&before, seed)?;
                ensure(
                    position(&now, seed)?.distance(centre) < CLOSE,
                    "Um vértice sozinho não gira em volta de si",
                )?;
                let mut turned = 0;
                for (id, p) in positions(&before) {
                    let q = position(&now, id)?;
                    if q.distance(p) < CLOSE {
                        continue;
                    }
                    turned += 1;
                    // Around the X axis through the seed: along an arc, at the same distance.
                    ensure(
                        ((q - centre).length() - (p - centre).length()).abs() < 1e-3
                            && (q.x - p.x).abs() < CLOSE,
                        &format!("O vizinho em {p} deveria girar num arco, foi a {q}"),
                    )?;
                    ensure(
                        (p.y - centre.y).abs() > CLOSE || (p.z - centre.z).abs() > CLOSE,
                        &format!("O ponto em {p}, sobre o eixo, não deveria se mover"),
                    )?;
                }
                ensure(turned > 0, "Os vizinhos deveriam girar junto")
            }
            "est_prop_scaled" => {
                self.prop_committed("Escalar componentes")?;
                let seed = self.prop_seed()?;
                let before = self.prop_before()?.clone();
                let now = self.prop_mesh(PLATE)?;
                let centre = position(&before, seed)?;
                ensure(
                    position(&now, seed)?.distance(centre) < CLOSE,
                    "Um vértice sozinho não muda com a escala",
                )?;
                let mut factors = Vec::new();
                for (id, p) in positions(&before) {
                    let q = position(&now, id)?;
                    ensure(
                        (q.y - p.y).abs() < CLOSE && (q.z - p.z).abs() < CLOSE,
                        &format!("A escala em X não muda Y nem Z: {p} foi a {q}"),
                    )?;
                    if (p.x - centre.x).abs() > 0.01 {
                        factors.push(((p - centre).length(), (q.x - centre.x) / (p.x - centre.x)));
                    }
                }
                let grown: Vec<_> = factors
                    .iter()
                    .filter(|(_, k)| (k - 1.).abs() > 1e-3)
                    .collect();
                ensure(!grown.is_empty(), "Os vizinhos deveriam mudar com a escala")?;
                let side = grown[0].1 > 1.;
                ensure(
                    grown.iter().all(|(_, k)| (*k > 1.) == side),
                    "Todos os vizinhos crescem, ou todos encolhem",
                )?;
                // The nearer, the closer to the whole factor.
                let mut by_distance = factors.clone();
                by_distance.sort_by(|a, b| a.0.total_cmp(&b.0));
                ensure(
                    by_distance
                        .windows(2)
                        .all(|w| (w[0].1 - 1.).abs() + 1e-4 >= (w[1].1 - 1.).abs()),
                    &format!("O fator cai com a distância: {by_distance:?}"),
                )
            }
            "est_prop_error_held" => {
                ensure(
                    probe.previewing && probe.dragging && probe.error.is_some(),
                    &format!(
                        "O raio mínimo deveria fazer a prévia cruzar uma face: {:?}",
                        probe.error
                    ),
                )?;
                ensure(
                    self.studio_shows("soltar mantém a última posição válida"),
                    "A linha de status deveria prometer a última posição válida",
                )?;
                ensure(self.prop_ring(), "O anel continua, na cor de aviso")?;
                self.studio_panel_fits()
            }
            "est_prop_kept" => {
                self.prop_committed("Mover componentes")?;
                ensure(
                    self.editor.console.messages.iter().any(|m| m == KEPT_LAST),
                    &format!("O aviso deveria dizer: {KEPT_LAST}"),
                )?;
                // The radius of the last valid preview, not the one that crossed.
                self.prop_card("Mover componentes", "0,52 m")?;
                let seed = self.prop_seed()?;
                let moved =
                    position(&self.prop_mesh(PLATE)?, seed)? - position(self.prop_before()?, seed)?;
                ensure(
                    moved.x > 0.15,
                    &format!("O vértice deveria ficar onde a alça o levou: {moved}"),
                )
            }
            "est_prop_object" => {
                ensure(probe.on && !self.prop_ring(), "No modo Objeto, nenhum anel")?;
                ensure(
                    self.studio_shows(
                        "Proporcional ligada · vale nos modos Face, Aresta e Vértice",
                    ),
                    "A linha de status deveria dizer onde a edição proporcional vale",
                )?;
                ensure(
                    self.editor.qa_icon_rect("Proporcional").is_some(),
                    "O botão continua na barra, apagado",
                )?;
                // The Malha card under the last operation's keeps the panel's width too.
                self.studio_panel_fits()
            }
            "est_prop_menu" => {
                ensure(
                    self.studio_shown("Edição proporcional") && self.studio_shown("O"),
                    "O menu Malha deveria ter Edição proporcional, com a tecla O",
                )?;
                self.studio_menu_order(&["MOVER", "Edição proporcional"])
            }
            "est_prop_menu_off" => {
                ensure(!probe.on, "A entrada do menu deveria desligar")?;
                ensure(
                    self.studio_shows("Edição proporcional desligada"),
                    "O aviso deveria dizer: Edição proporcional desligada",
                )
            }
            "est_prop_view_mark" => {
                ensure(
                    probe.on && probe.connected,
                    "Ligada, com Só a parte ligada, para a Vizinha",
                )?;
                let mesh = self.studio_mesh()?.clone();
                let ids = &self.editor.mesh_components().ids;
                let rim = vertex_at(&mesh, glam::Vec3::from(RIM))?;
                ensure(
                    ids == &vec![rim],
                    &format!("O vértice da borda de cima deveria estar selecionado: {ids:?}"),
                )?;
                self.undo_mark = self.editor.qa_history().0;
                self.mesh_before = Some(mesh);
                Ok(())
            }
            "est_prop_view_held" => {
                ensure(
                    probe.previewing && probe.view == Some("Topo"),
                    &format!("A prévia deveria medir na vista Topo: {:?}", probe.view),
                )?;
                ensure(self.prop_ring(), "O anel acompanha o arrasto")
            }
            "est_prop_view_plane" => {
                self.prop_committed("Mover componentes")?;
                let before = self.prop_before()?.clone();
                let now = self.prop_mesh(NEIGHBOUR)?;
                let rim = vertex_at(&before, glam::Vec3::from(RIM))?;
                let delta = position(&now, rim)? - position(&before, rim)?;
                ensure(
                    delta.x > 0.02,
                    &format!("A borda deveria sair em X: {delta}"),
                )?;
                // Each front vertex and the one behind it moved together: the view sees them as
                // one point, and the walls stay as they were.
                let mut pairs = 0;
                for (id, p) in positions(&before) {
                    if p.y.abs() > CLOSE {
                        continue;
                    }
                    let twin = vertex_at(&before, p - glam::Vec3::new(0., THICKNESS, 0.))?;
                    let front = position(&now, id)? - p;
                    let back = position(&now, twin)? - position(&before, twin)?;
                    ensure(
                        (front - back).length() < CLOSE,
                        &format!("Em {p}, frente {front} e trás {back} deveriam andar juntas"),
                    )?;
                    if front.length() > CLOSE {
                        pairs += 1;
                    }
                }
                ensure(
                    pairs >= 3,
                    &format!("A borda e vizinhos deveriam andar aos pares: {pairs}"),
                )?;
                ensure(
                    self.studio_shown("Na vista Topo, o raio mede como a vista vê."),
                    "O cartão deveria dizer que o raio mede na vista pronta",
                )?;
                self.studio_panel_fits()
            }
            _ => Err(format!("Verificação desconhecida: {label}")),
        }
    }
}

#[test]
#[ignore = "Native WGPU window: edição proporcional on a grid, a loose chip and a thickened plate"]
#[cfg(target_os = "windows")]
fn native_estudio_proportional_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("estudio/proporcional");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-estudio-proporcional-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Estúdio: proporcional", SceneKind::ThreeD).unwrap();
    let mut plate = Entity::new(PLATE, None);
    plate.mesh = Some(plate_with_chip());
    let mut neighbour = Entity::new(NEIGHBOUR, None);
    neighbour.mesh = Some(slab());
    neighbour.transform.position = [2.5, 0., 0.];
    project.scenes[0].entities.extend([plate, neighbour]);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA Estúdio: proporcional",
        eframe::NativeOptions {
            persist_window: false,
            renderer: eframe::Renderer::Wgpu,
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1440., 900.])
                .with_active(false),
            event_loop_builder: Some(Box::new(|b| {
                b.with_any_thread(true);
            })),
            ..Default::default()
        },
        Box::new(move |cc| {
            let mut qa = NativeQa::new(cc, path, artifacts, shared);
            let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
            let options = [Action::ClickControl(OPTIONS), Action::Wait(4)];
            let mut actions = vec![
                // The notice of the old layout would keep the toasts out of sight.
                Action::Click("Dispensar"),
                Action::Wait(3),
                Action::SelectEntity(PLATE),
                Action::Click("Estúdio"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                // Moves of a few centimetres: without the 0,25 m grid.
                Action::Click("Visualização"),
                Action::Wait(3),
                Action::Click("Encaixe na grade"),
                Action::Wait(2),
                Action::Click("Visualização"),
                Action::Wait(3),
                Action::Key(Key::Num4, false),
                Action::Wait(2),
                Action::ComponentClick(CENTRE, false),
                Action::Wait(3),
                Action::Check("est_prop_start"),
                // O: the switch, its toast, the ring, the dots and the status line.
                Action::Key(Key::O, false),
                Action::Wait(4),
                Action::Check("est_prop_on"),
                Action::Screenshot("anel.png"),
            ];
            actions.extend(options.clone());
            actions.extend([
                Action::Check("est_prop_popover"),
                Action::Screenshot("opcoes.png"),
                Action::EditValue("Raio", "0,3"),
                Action::Wait(4),
                Action::Check("est_prop_radius"),
            ]);
            actions.extend(options.clone());
            actions.extend([
                Action::Check("est_prop_closed"),
                Action::Screenshot("barra-e-status.png"),
                // A drag of the centre vertex: the neighbours by their weights, the Lasca and
                // the Vizinha still; the wheel widens the radius in the same drag.
                Action::Check("est_prop_mark"),
                Action::GizmoBy {
                    local: CENTRE,
                    by: [0.06, 0., 0.],
                    hold: true,
                },
                Action::Wait(4),
                Action::Check("est_prop_partial"),
                Action::WheelHold(2.),
                Action::Wait(4),
                Action::Check("est_prop_wheel"),
                Action::Screenshot("roda.png"),
                Action::Release,
                Action::Wait(4),
                Action::Check("est_prop_released"),
                Action::Screenshot("cartao.png"),
                // ] adjusts that move; the card's Só a parte ligada takes the Lasca along.
                Action::Key(Key::CloseBracket, false),
                Action::Wait(4),
                Action::Check("est_prop_bracket"),
                Action::ClickControl(CONNECTED),
                Action::Wait(4),
                Action::Check("est_prop_island"),
                Action::Wait(4),
                Action::Check("est_prop_behind"),
                Action::Screenshot("pontos-atras.png"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("est_prop_undone"),
                Action::Chord(Key::Y, ctrl),
                Action::Wait(4),
                Action::Check("est_prop_redone"),
                // The smallest radius makes the faces cross: the release keeps the last valid.
                Action::Check("est_prop_mark"),
                Action::Key(Key::W, false),
                Action::Wait(3),
                Action::GizmoBy {
                    local: CENTRE,
                    by: [0.2, 0., 0.],
                    hold: true,
                },
                Action::Wait(4),
                Action::WheelHold(-40.),
                Action::Wait(4),
                Action::Check("est_prop_error_held"),
                Action::Screenshot("erro.png"),
                Action::Release,
                Action::Wait(4),
                Action::Check("est_prop_kept"),
                // The warning would keep the toasts out of sight while it shows.
                Action::Click("Dispensar"),
                Action::Wait(3),
            ]);
            // The wheel left the session at the smallest radius: 0,5 m from the options.
            actions.extend(options.clone());
            actions.extend([Action::EditValue("Raio", "0,5"), Action::Wait(3)]);
            actions.extend(options.clone());
            actions.extend([
                // Girar: Esc in the middle changes nothing, then a turn of the neighbours.
                Action::Check("est_prop_mark"),
                Action::Key(Key::E, false),
                Action::Wait(3),
                Action::GizmoCancel(80.),
                Action::Wait(4),
                Action::Check("est_prop_cancelled"),
                Action::GizmoDelta(60.),
                Action::Wait(4),
                Action::Check("est_prop_rotated"),
                // Escalar along X.
                Action::Check("est_prop_mark"),
                Action::Key(Key::R, false),
                Action::Wait(3),
                Action::GizmoDelta(50.),
                Action::Wait(4),
                Action::Check("est_prop_scaled"),
                // Object mode: the button muted, no ring; the Malha menu's entry turns it off.
                Action::Key(Key::Num1, false),
                Action::Wait(4),
                Action::Check("est_prop_object"),
                Action::Screenshot("objeto.png"),
                Action::Click("Malha"),
                Action::Wait(4),
                Action::Check("est_prop_menu"),
                Action::Screenshot("menu-malha.png"),
                Action::Click("Edição proporcional"),
                Action::Wait(4),
                Action::Check("est_prop_menu_off"),
                // The thickened plate from the Topo view: measured as the view sees it.
                Action::Click("Voltar à cena"),
                Action::Wait(3),
                Action::SelectEntity(NEIGHBOUR),
                Action::Click("Estúdio"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                Action::Chord(Key::Num5, Modifiers::ALT),
                Action::Wait(4),
                Action::Key(Key::Num4, false),
                Action::Wait(2),
                Action::ComponentClick(RIM, false),
                Action::Wait(3),
                Action::Key(Key::O, false),
                Action::Wait(3),
            ]);
            actions.extend(options.clone());
            // The wheel left the session at the smallest radius: 0,3 m again, and the gate on.
            actions.extend([
                Action::ClickControl(CONNECTED),
                Action::Wait(3),
                Action::EditValue("Raio", "0,3"),
                Action::Wait(3),
            ]);
            actions.extend(options);
            actions.extend([
                Action::Check("est_prop_view_mark"),
                Action::Key(Key::W, false),
                Action::Wait(3),
                Action::GizmoBy {
                    local: RIM,
                    by: [0.05, 0., 0.],
                    hold: true,
                },
                Action::Wait(4),
                Action::Check("est_prop_view_held"),
                Action::Screenshot("vista-pronta.png"),
                Action::Release,
                Action::Wait(4),
                Action::Check("est_prop_view_plane"),
                Action::Screenshot("vista-pronta-cartao.png"),
            ]);
            qa.actions = VecDeque::from(actions);
            Ok(Box::new(qa))
        }),
    )
    .unwrap();
    let r = report.lock().unwrap();
    let text = format!(
        "Concluído: {}\nErro: {:?}\n{}\nCapturas: {:?}",
        r.done,
        r.error,
        r.steps.join("\n"),
        r.screenshots
    );
    std::fs::write(output.join("native-estudio-proporcional.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}
