//! The Studio without its old blocks: a vertex moves, the brush erases and keeps its strength,
//! the collider stays out of the way, the timeline answers to the keyboard and the piece can be
//! seen from each side with no perspective. A second flow selects loops and connected parts and
//! welds, dissolves, copies, mirrors and thickens the mesh from the Malha menu and its keys.
//! A third draws the piece without its painting, as its edges and with them over it, and puts
//! a reference image behind it in a ready-made view. A fourth separates faces into a new piece,
//! joins pieces back by the Hierarchy's menu and by Ctrl+J, and adds the four new shapes.
use super::*;
use crate::app::StudioBackdrop;
mod animation;
mod curves;
mod proportional;
use oxy_core::{
    animation::Clip,
    document::*,
    geometry::{self, selection::Mode},
    painting::PaintImage,
};
use oxy_render::{CameraView, DisplayMode};

const TRANSLUCENT: [u8; 4] = [255, 0, 0, 128];
const TEXTURE_BASE: [u8; 4] = [235, 231, 218, 255];
/// Vertices, edges and faces of the piece of the modeling flow: a cube with one loop cut.
const CUT_CUBE: (usize, usize, usize) = (12, 20, 10);
/// The middle of the edge of that cut on the top of the cube, in the piece's coordinates.
const TOP_CUT: [f32; 3] = [0., 0.5, 0.];
/// A corner of the top and the end of the cut beside it, half a metre apart.
const CORNER: [f32; 3] = [0.5, 0.5, 0.5];
const CUT_END: [f32; 3] = [0., 0.5, 0.5];
/// The face on the +X side, and the half of the top away from it.
const SIDE_FACE: [f32; 3] = [0.5, -0.2, -0.2];
const TOP_FACE: [f32; 3] = [-0.25, 0.5, 0.];

impl NativeQa {
    fn studio_pixels(&self) -> Result<&PaintImage, String> {
        let selected = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
        let entity = self.editor.scene().entity(selected).ok_or("Peça ausente")?;
        let texture = entity.material.texture.as_ref().ok_or("Textura ausente")?;
        self.editor
            .state
            .images
            .get(texture)
            .ok_or("Pixels ausentes".into())
    }
    /// Pixels the last stroke left, compared to the opaque texture this test starts with.
    fn studio_paint_colors(&self) -> Result<std::collections::HashSet<[u8; 4]>, String> {
        let pixels = self.studio_pixels()?;
        Ok(pixels
            .pixels
            .chunks_exact(4)
            .map(|p| [p[0], p[1], p[2], p[3]])
            .collect())
    }
    /// The triangles of the selected face, as sorted vertex ids whatever its corner order.
    fn studio_fold_triangles(&self) -> Result<Vec<[u32; 3]>, String> {
        let selected = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
        let entity = self.editor.scene().entity(selected).ok_or("Peça ausente")?;
        let mesh = entity.mesh.as_ref().ok_or("A peça deveria ser uma malha")?;
        let components = self.editor.mesh_components();
        let &face = components.ids.first().ok_or("Nenhuma face selecionada")?;
        ensure(
            mesh.prepared().folded.contains(&face),
            "A face selecionada deveria estar dobrada",
        )?;
        let corners = &mesh.face(face).ok_or("Face ausente")?.corners;
        let mut triangles: Vec<_> = mesh
            .prepared()
            .triangles
            .iter()
            .filter(|t| t.face == face)
            .map(|t| {
                let mut vertices = t.corners.map(|i| corners[i].vertex);
                vertices.sort_unstable();
                vertices
            })
            .collect();
        triangles.sort_unstable();
        Ok(triangles)
    }
    fn studio_mesh(&self) -> Result<&geometry::EditableMesh, String> {
        let selected = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
        let entity = self.editor.scene().entity(selected).ok_or("Peça ausente")?;
        entity
            .mesh
            .as_ref()
            .ok_or("A peça deveria ser uma malha".into())
    }
    /// Vertices, edges and faces of the piece as the scene shows it now, a preview included.
    fn studio_counts(&self) -> Result<(usize, usize, usize), String> {
        let data = self.studio_mesh()?.data();
        Ok((data.vertices.len(), data.edges.len(), data.faces.len()))
    }
    /// Whether a text with exactly these words is on the screen.
    fn studio_shown(&self, text: &str) -> bool {
        self.surface.texts.iter().any(|t| t.text == text)
    }
    /// Whether some text on the screen has these words in it.
    fn studio_shows(&self, part: &str) -> bool {
        self.surface.texts.iter().any(|t| t.text.contains(part))
    }
    /// Every text of the Propriedades panel beside the view ends inside the window, short of
    /// its card's right margin: a card wider than the panel pushes its right column past the
    /// edge, where it is cut (a cut text ends at the window's edge).
    pub(super) fn studio_panel_fits(&self) -> Result<(), String> {
        let view = self.surface.native_viewport.ok_or("Viewport ausente")?;
        let screen = self.surface.screen.ok_or("Janela ausente")?;
        let cut: Vec<String> = self
            .surface
            .texts
            .iter()
            .filter(|t| t.rect.left() > view.right() && view.y_range().contains(t.rect.center().y))
            .filter(|t| t.rect.right() > screen.right() - 6.)
            .map(|t| format!("{:?} até {:.0}", t.text, t.rect.right()))
            .collect();
        ensure(
            cut.is_empty(),
            &format!(
                "O painel Propriedades passa da borda da janela ({:.0}): {}",
                screen.right(),
                cut.join(", ")
            ),
        )
    }
    /// The selection is `count` components of `mode`, and the status line counts them as `title`.
    fn studio_selected(&self, mode: Mode, count: usize, title: &str) -> Result<(), String> {
        let (found, selected, preview, _) = self.editor.qa_mesh_info();
        ensure(
            found == mode && selected == count && !preview,
            &format!("Esperados {count} componentes em {mode:?}, há {selected} em {found:?}"),
        )?;
        ensure(
            self.studio_shown(title),
            &format!("A linha de status deveria dizer: {title}"),
        )
    }
    /// An operation applied in one step of the undo since `est_mark`, with no preview left, gave
    /// the piece these vertices, edges and faces.
    fn studio_applied(&self, counts: (usize, usize, usize), steps: usize) -> Result<(), String> {
        let (_, _, preview, undo) = self.editor.qa_mesh_info();
        ensure(!preview, "Não deveria sobrar prévia")?;
        ensure(
            undo == self.undo_mark + steps,
            &format!(
                "Esperados {steps} passos de desfazer desde a marca {}: há {undo}",
                self.undo_mark
            ),
        )?;
        let found = self.studio_counts()?;
        ensure(
            found == counts,
            &format!("Vértices, arestas e faces: {found:?}, esperados {counts:?}"),
        )
    }
    /// A card open on its preview, with this title, and the piece previewed with these vertices
    /// and faces. Nothing is in the undo yet.
    fn studio_card(&self, title: &str, vertices: usize, faces: usize) -> Result<(), String> {
        let (_, _, preview, _) = self.editor.qa_mesh_info();
        ensure(
            preview && self.editor.mesh_operation_active(),
            &format!("O cartão {title} deveria estar em prévia"),
        )?;
        ensure(
            self.studio_shown(title) && self.studio_shown("Em prévia"),
            &format!("O cartão deveria mostrar {title} e Em prévia"),
        )?;
        ensure(
            self.studio_shown("Aplicar") && self.studio_shown("Cancelar"),
            "O cartão deveria ter Cancelar e Aplicar",
        )?;
        let (found_vertices, _, found_faces) = self.studio_counts()?;
        ensure(
            (found_vertices, found_faces) == (vertices, faces),
            &format!(
                "Prévia com {found_vertices} vértices e {found_faces} faces, esperados {vertices} e {faces}"
            ),
        )
    }
    /// The entries of the open Malha menu are these, from top to bottom. The menu's captions are
    /// in capitals, and its entries start within a few points of them.
    fn studio_menu_order(&self, entries: &[&str]) -> Result<(), String> {
        let left = self
            .surface
            .texts
            .iter()
            .find(|t| t.text == entries[0])
            .ok_or_else(|| format!("O menu deveria mostrar {}", entries[0]))?
            .rect
            .left();
        let mut above = f32::NEG_INFINITY;
        for entry in entries {
            let top = self
                .surface
                .texts
                .iter()
                .filter(|t| t.text == *entry && (t.rect.left() - left).abs() < 48.)
                .map(|t| t.rect.top())
                .fold(f32::INFINITY, f32::min);
            ensure(top.is_finite(), &format!("O menu deveria mostrar {entry}"))?;
            ensure(top > above, &format!("{entry} está fora de ordem no menu"))?;
            above = top;
        }
        Ok(())
    }
    pub(super) fn check_studio(&mut self, label: &str) -> Result<(), String> {
        if label.starts_with("est_anim_") {
            return self.check_studio_animation(label);
        }
        if label.starts_with("est_uv_") {
            return self.check_studio_uv(label);
        }
        if label.starts_with("est_prop_") {
            return self.check_studio_proportional(label);
        }
        if label.starts_with("est_curve_") {
            return self.check_studio_curves(label);
        }
        let collider_shown = self
            .surface
            .texts
            .iter()
            .any(|t| t.text.contains("Colisor sólido"));
        match label {
            "est_mark" => {
                self.undo_mark = self.editor.qa_mesh_info().3;
                Ok(())
            }
            "est_base" => self.studio_applied(CUT_CUBE, 0),
            "est_loop" | "est_ring" => {
                type Around = fn(&geometry::EditableMesh, u32) -> Vec<u32>;
                let (count, title, around): (_, _, Around) = if label == "est_loop" {
                    (4, "4 arestas selecionadas", geometry::selection::edge_loop)
                } else {
                    (6, "6 arestas selecionadas", geometry::selection::edge_ring)
                };
                self.studio_selected(Mode::Edge, count, title)?;
                let sorted = |mut ids: Vec<u32>| {
                    ids.sort_unstable();
                    ids
                };
                let ids = self.editor.mesh_components().ids.clone();
                let expected = around(self.studio_mesh()?, ids[0]);
                ensure(
                    sorted(ids) == sorted(expected),
                    "A seleção não é o loop (ou o anel) da aresta clicada",
                )?;
                ensure(
                    self.studio_shown("Alt+clique seleciona o loop · duplo clique, o conectado"),
                    "A linha de status deveria ensinar o loop e o conectado",
                )
            }
            // Shift+Alt on half of the front edge of the top: its loop is the two halves.
            "est_ring_plus" => self.studio_selected(Mode::Edge, 8, "8 arestas selecionadas"),
            "est_menu" => {
                self.studio_menu_order(&[
                    "SELEÇÃO",
                    "Inverter seleção",
                    "Selecionar conectado",
                    "Selecionar loop",
                    "Selecionar anel",
                    "EDITAR",
                    "Mesclar vértices",
                    "Dissolver",
                    "Duplicar faces",
                    "Excluir componentes",
                    "Triangular faces",
                    "Trocar diagonal",
                    "PEÇA",
                    "Espelhar geometria…",
                    "Dar espessura…",
                    "Separar em nova peça",
                    "TODAS AS OPERAÇÕES",
                    "Extrudir",
                    "Ajuda da modelagem",
                ])?;
                for shortcut in [
                    "Shift+I",
                    "Ctrl+L",
                    "Alt+clique",
                    "Ctrl+Alt+clique",
                    "Ctrl+Delete",
                    "Ctrl+D",
                    "Delete",
                    "Shift+D",
                ] {
                    ensure(
                        self.studio_shown(shortcut),
                        &format!("O menu deveria mostrar o atalho {shortcut}"),
                    )?;
                }
                ensure(
                    self.studio_shows("Separar em nova peça"),
                    "A seção Peça deveria oferecer Separar em nova peça",
                )
            }
            "est_merge_menu" => {
                self.studio_menu_order(&[
                    "No centro",
                    "No primeiro selecionado",
                    "No último selecionado",
                    "Por distância…",
                ])?;
                ensure(
                    self.studio_shown("Shift+M"),
                    "No centro deveria mostrar Shift+M",
                )
            }
            "est_hover_duplicate" => {
                let entry = self
                    .surface
                    .texts
                    .iter()
                    .find(|t| t.text == "Duplicar faces")
                    .ok_or("O menu deveria mostrar Duplicar faces")?
                    .rect
                    .center();
                self.events.push_back(vec![Event::PointerMoved(entry)]);
                Ok(())
            }
            "est_disabled_reason" => ensure(
                self.studio_shown("Selecione as faces a duplicar, no modo Face."),
                "Duplicar faces, desligado no modo Aresta, deveria dizer o motivo",
            ),
            "est_menu_refused" => {
                self.studio_applied(CUT_CUBE, 0)?;
                ensure(
                    !self
                        .editor
                        .console
                        .messages
                        .last()
                        .is_some_and(|m| m.contains("Selecione as faces a duplicar")),
                    "O item desligado não deveria começar a operação",
                )
            }
            "est_duplicate_hint" => {
                ensure(
                    self.editor.scene().entities.len() == self.initial_entities
                        && self.editor.qa_mesh_info().3 == self.undo_mark,
                    "Ctrl+D no modo Aresta não pode duplicar a peça nem mudar o projeto",
                )?;
                ensure(
                    self.studio_shows("Ctrl+D não duplica arestas nem vértices"),
                    "A linha de status deveria dizer onde o Ctrl+D vale",
                )
            }
            "est_duplicated" => {
                self.studio_selected(Mode::Face, 1, "1 face selecionada")?;
                self.studio_applied((16, 24, 11), 1)?;
                ensure(
                    self.editor.scene().entities.len() == self.initial_entities,
                    "Ctrl+D no modo Face não pode duplicar a peça",
                )?;
                ensure(
                    self.editor.transform_ui.gizmo == crate::app::Gizmo::Move,
                    "As cópias deveriam ficar com a ferramenta Mover",
                )?;
                ensure(
                    !self.studio_shows("Última operação"),
                    "Duplicar faces não tem ajuste de última operação",
                )
            }
            "est_copy_moved" => {
                self.studio_applied((16, 24, 11), 2)?;
                let (_, max) = self.studio_mesh()?.prepared().bounds.ok_or("Malha vazia")?;
                ensure(
                    max.x > 0.51,
                    &format!("A cópia deveria ter saído do lugar: até x = {}", max.x),
                )
            }
            // The copy is a part of its own: the ten faces of the cube, without it.
            "est_connected" => {
                self.studio_selected(Mode::Face, 10, "10 faces selecionadas")?;
                let (_, _, faces) = self.studio_counts()?;
                ensure(faces == 11, &format!("Esperadas 11 faces, há {faces}"))
            }
            "est_merged" => {
                self.studio_selected(Mode::Vertex, 1, "1 vértice selecionado")?;
                self.studio_applied((11, 19, 10), 1)?;
                ensure(
                    self.studio_shown("2 vértices mesclados em 1"),
                    "A linha de status deveria dizer quantos vértices foram mesclados",
                )?;
                ensure(
                    !self.studio_shows("Última operação"),
                    "Mesclar no centro não tem ajuste de última operação",
                )
            }
            "est_distance_card" => {
                self.studio_card("Mesclar por distância", 12, 10)?;
                ensure(
                    self.studio_shown("Vértices selecionados"),
                    "O alcance deveria ser o dos vértices selecionados",
                )?;
                ensure(
                    self.studio_shown("Nenhum vértice mais perto de outro que a distância"),
                    "A 0,01 m o cartão deveria dizer que nada se junta",
                )
            }
            "est_distance_applied" => {
                self.studio_applied((11, 19, 10), 1)?;
                ensure(
                    self.studio_shows("Última operação · Mesclar por distância"),
                    "Mesclar por distância deveria ficar como última operação",
                )?;
                ensure(
                    self.studio_shown("2 vértices mesclados em 1"),
                    "A linha de status deveria dizer quantos vértices foram mesclados",
                )
            }
            "est_dissolved" => {
                self.studio_selected(Mode::Edge, 0, "Nenhuma aresta selecionada")?;
                self.studio_applied((8, 12, 6), 1)
            }
            "est_mirror_refused" => {
                self.studio_card("Espelhar geometria", 12, 10)?;
                ensure(
                    self.studio_shows("de um lado só do plano"),
                    "O cartão deveria mostrar a recusa da solda",
                )?;
                ensure(
                    self.studio_shown("Ligado"),
                    "A solda recusada deveria aparecer ligada",
                )?;
                ensure(
                    self.editor.qa_mesh_info().3 == self.undo_mark,
                    "Uma prévia recusada não entra no histórico",
                )
            }
            "est_mirror_preview" => {
                self.studio_card("Espelhar geometria", 24, 20)?;
                ensure(
                    self.studio_shown("Desligado"),
                    "A solda deveria aparecer desligada",
                )
            }
            "est_mirror_applied" => {
                self.studio_applied((24, 40, 20), 1)?;
                ensure(
                    self.editor.qa_mesh_info().0 == Mode::Object,
                    "Espelhar a peça não troca o modo Objeto",
                )?;
                ensure(
                    self.studio_shows("Última operação · Espelhar geometria"),
                    "Espelhar geometria deveria ficar como última operação",
                )
            }
            "est_open" => {
                let (_, _, faces) = self.studio_counts()?;
                ensure(faces == 9, &format!("Esperadas 9 faces, há {faces}"))
            }
            // The nine faces, their backs and a wall on each of the four edges of the opening.
            "est_thick_preview" => self.studio_card("Dar espessura", 24, 22),
            "est_thick_applied" => {
                let (_, _, preview, undo) = self.editor.qa_mesh_info();
                ensure(
                    !preview && undo == self.undo_mark + 1,
                    "Dar espessura deveria ser um passo de desfazer, sem prévia",
                )?;
                let (vertices, _, faces) = self.studio_counts()?;
                ensure(
                    (vertices, faces) == (24, 22),
                    &format!("{vertices} vértices e {faces} faces, esperados 24 e 22"),
                )?;
                // Every wall is 0,1 m thick, the corners included. Only the two walls of the
                // opening that end under what is left of the top bend, where rim and top meet.
                let mesh = self.studio_mesh()?;
                ensure(
                    mesh.data()
                        .vertices
                        .iter()
                        .any(|v| (v.position[0] - 0.4).abs() < 1e-3),
                    "O verso deveria ficar a 0,1 m da superfície",
                )?;
                let folded = mesh.prepared().folded.len();
                ensure(
                    folded <= 2,
                    &format!("Dar espessura dobrou {folded} faces, esperadas 2 no máximo"),
                )?;
                ensure(
                    self.studio_shows("Última operação · Dar espessura"),
                    "Dar espessura deveria ficar como última operação",
                )
            }
            "est_thick_undone" => {
                let (_, _, preview, undo) = self.editor.qa_mesh_info();
                let (_, _, faces) = self.studio_counts()?;
                ensure(
                    !preview && undo == self.undo_mark && faces == 9,
                    &format!("Ctrl+Z deveria devolver as 9 faces: há {faces}"),
                )
            }
            "est_no_collider" => ensure(
                !collider_shown,
                "O colisor da peça não deveria cobrir a modelagem",
            ),
            "est_collider_tool" => ensure(
                collider_shown,
                "A ferramenta Colisor precisa mostrar a caixa da peça",
            ),
            "est_vertex_selected" => {
                let (mode, count, _, _) = self.editor.qa_mesh_info();
                ensure(
                    mode == Mode::Vertex && count == 1,
                    &format!("Esperado um vértice selecionado, há {count}"),
                )
            }
            "est_vertex_moved" => {
                let id = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
                let entity = self.editor.scene().entity(id).ok_or("Peça ausente")?;
                let mesh = entity.mesh.as_ref().ok_or("A peça deveria ser uma malha")?;
                ensure(
                    !mesh.prepared().folded.is_empty(),
                    "Mover um vértice deveria dobrar as faces em volta",
                )?;
                ensure(
                    mesh.data().faces.iter().all(|f| f.corners.len() == 4),
                    "As faces continuam com quatro lados",
                )?;
                ensure(
                    !self
                        .surface
                        .texts
                        .iter()
                        .any(|t| t.text.contains("não plana")),
                    "Nenhuma recusa deveria aparecer",
                )
            }
            "est_fold_selected" => {
                let (mode, count, _, undo) = self.editor.qa_mesh_info();
                ensure(
                    mode == Mode::Face && count == 1,
                    &format!("Esperada uma face selecionada, há {count}"),
                )?;
                let shown = |label: &str| self.surface.texts.iter().any(|t| t.text == label);
                ensure(
                    shown("1 face dobrada selecionada"),
                    "O chip deveria dizer que a face está dobrada",
                )?;
                ensure(
                    shown("Trocar diagonal"),
                    "O cartão Malha deveria oferecer Trocar diagonal",
                )?;
                ensure(
                    self.surface.fold_dashes > 0,
                    "A linha tracejada da dobra deveria aparecer na face selecionada",
                )?;
                self.fold_before = Some((self.studio_fold_triangles()?, undo));
                Ok(())
            }
            "est_mesh_card" => {
                // The compact card: four equal cells with the mesh's numbers over their names,
                // what is selected and folded in one line, no chevron and no hint under the
                // button.
                let mesh = self.studio_mesh()?;
                let data = mesh.data();
                let counts = [
                    data.vertices.len(),
                    data.edges.len(),
                    data.faces.len(),
                    mesh.prepared().triangles.len(),
                ];
                let mut cells = Vec::new();
                for (count, name) in
                    counts
                        .iter()
                        .zip(["vértices", "arestas", "faces", "triângulos"])
                {
                    let cell = self
                        .editor
                        .qa_icon_rect(&format!("Malha: {name}"))
                        .ok_or_else(|| format!("O cartão Malha não tem a célula de {name}"))?;
                    let inside = |text: &str| {
                        self.surface
                            .texts
                            .iter()
                            .any(|t| t.text == text && cell.contains(t.rect.center()))
                    };
                    ensure(
                        inside(&count.to_string()) && inside(name),
                        &format!("A célula de {name} deveria mostrar {count}"),
                    )?;
                    cells.push(cell);
                }
                ensure(
                    cells.windows(2).all(|pair| {
                        (pair[0].width() - pair[1].width()).abs() < 0.5
                            && (pair[0].top() - pair[1].top()).abs() < 0.5
                            && pair[1].left() > pair[0].right()
                    }),
                    &format!("As quatro células deveriam ser iguais, lado a lado: {cells:?}"),
                )?;
                for text in [
                    "Editável",
                    "Selecionado",
                    "1 face",
                    "Dobra",
                    "Trocar diagonal",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O cartão Malha deveria mostrar {text}"),
                    )?;
                }
                for gone in [
                    "Componentes",
                    "Triângulos",
                    "Borda interna e arredondar pedem faces planas.",
                ] {
                    ensure(
                        !self.studio_shown(gone),
                        &format!("O cartão Malha compacto não tem {gone}"),
                    )?;
                }
                ensure(
                    self.editor.qa_icon_rect("Recolher Malha").is_none()
                        && self.editor.qa_icon_rect("Expandir Malha").is_none(),
                    "O cartão Malha fica sempre aberto, sem seta",
                )
            }
            "est_no_fold_line" => ensure(
                self.surface.fold_dashes == 0,
                "A linha da dobra só aparece com a face selecionada no modo Face",
            ),
            "est_palette_note" => ensure(
                self.studio_shows("Clique escolhe a cor, clique direito a segunda.")
                    && self.editor.qa_icon_rect("Transparente").is_some(),
                "O popup das cores deveria explicar a paleta e ter o quadro Transparente",
            ),
            "est_diagonal_swapped" => {
                let (triangles, undo) = self.fold_before.clone().ok_or("Dobra de base ausente")?;
                let (mode, count, preview, after) = self.editor.qa_mesh_info();
                ensure(
                    mode == Mode::Face && count == 1 && !preview,
                    "A troca deveria manter a seleção, sem deixar prévia",
                )?;
                ensure(
                    after == undo + 1,
                    &format!("A troca deveria ser um passo de desfazer: {undo} → {after}"),
                )?;
                ensure(
                    self.studio_fold_triangles()? != triangles,
                    "Shift+D não trocou os triângulos da face",
                )?;
                ensure(
                    !self
                        .surface
                        .texts
                        .iter()
                        .any(|t| t.text.contains("Última operação")),
                    "A troca da diagonal não tem ajuste de última operação",
                )
            }
            "est_diagonal_undone" => {
                let (triangles, undo) = self.fold_before.clone().ok_or("Dobra de base ausente")?;
                let (_, _, _, after) = self.editor.qa_mesh_info();
                ensure(
                    after == undo,
                    &format!("Ctrl+Z deveria voltar um passo: {undo} → {after}"),
                )?;
                ensure(
                    self.studio_fold_triangles()? == triangles,
                    "Ctrl+Z não devolveu a diagonal anterior",
                )
            }
            "est_paint_colour" => {
                self.editor.qa_paint_color(TRANSLUCENT);
                Ok(())
            }
            "est_translucent_once" => {
                // A click and a drag over the same line: every touched pixel got one coat.
                let colors = self.studio_paint_colors()?;
                let mut one_coat = PaintImage::new(1, 1, TEXTURE_BASE)?;
                one_coat.brush([0.5, 0.5], 1., TRANSLUCENT);
                let coat = one_coat.pixel(0, 0);
                ensure(
                    colors.contains(&coat),
                    &format!("A pincelada não deixou uma demão: {colors:?}"),
                )?;
                ensure(
                    colors.len() == 2 && colors.contains(&TEXTURE_BASE),
                    &format!("A cor translúcida acumulou no traço: {colors:?}"),
                )
            }
            "est_eraser_cleared" => {
                // The same drag as the translucent stroke: nothing of that coat may be left.
                let colors = self.studio_paint_colors()?;
                ensure(
                    colors.len() == 2 && colors.contains(&[0; 4]) && colors.contains(&TEXTURE_BASE),
                    &format!("A Borracha não apagou o traço inteiro: {colors:?}"),
                )?;
                ensure(
                    self.editor.qa_brush_color() == TRANSLUCENT,
                    "A Borracha não pode trocar a cor do pincel",
                )?;
                ensure(
                    self.surface
                        .texts
                        .iter()
                        .any(|t| t.text == "Borracha · raio 7 px"),
                    "O status deveria mostrar a Borracha e o raio",
                )
            }
            "est_erased" => {
                let colors = self.studio_paint_colors()?;
                ensure(
                    colors.contains(&[0; 4]),
                    &format!("O pincel transparente não apagou: {colors:?}"),
                )
            }
            "est_time_start" => {
                self.editor.studio.animation.time = 0.;
                self.editor.studio.playing = false;
                Ok(())
            }
            "est_playing" => ensure(self.editor.studio.playing, "Espaço não reproduziu"),
            "est_paused" => {
                ensure(!self.editor.studio.playing, "Espaço não pausou")?;
                self.editor.studio.animation.time = 0.;
                Ok(())
            }
            "est_one_frame" => studio_time(self, 1.0 / 60.0),
            "est_ten_frames" => studio_time(self, 11.0 / 60.0),
            "est_end" => studio_time(self, 1.0),
            "est_start" => studio_time(self, 0.0),
            "est_neutral_default" => {
                ensure(
                    self.editor.view.studio_backdrop == StudioBackdrop::Neutral,
                    "O Estúdio deveria abrir no fundo neutro",
                )?;
                self.selection_before_views = Some((
                    self.editor.selected.clone(),
                    self.editor.selection.ids.clone(),
                ));
                self.studio_view(None, false, "Perspectiva · Alt+0 alterna a projeção")
            }
            "est_neutral_pixels" => {
                let (stage, grid, total) = self.studio_stage_pixels("neutral-stage.png")?;
                ensure(
                    stage * 5 > total,
                    &format!("O fundo neutro não aparece na tela: {stage} de {total} pixels"),
                )?;
                ensure(
                    grid < 100,
                    &format!("A grade deveria começar oculta: {grid} pixels"),
                )
            }
            "est_grid_pixels" => {
                let (_, grid, _) = self.studio_stage_pixels("neutral-grid.png")?;
                ensure(
                    grid > 100,
                    &format!("Mostrar grade não mostra a grade: {grid} pixels"),
                )
            }
            "est_grid_moving" => ensure(
                self.editor.renderer.show_grid,
                "A grade deveria aparecer enquanto a peça se move",
            ),
            "est_grid_hidden" => ensure(
                !self.editor.renderer.show_grid,
                "A grade deveria sumir ao soltar a peça",
            ),
            "est_alt_front" => self.studio_view(
                Some(CameraView::Front),
                true,
                "Ortográfica · Frente · Alt+0 alterna a projeção",
            ),
            "est_alt_top" => self.studio_view(
                Some(CameraView::Top),
                true,
                "Ortográfica · Topo · Alt+0 alterna a projeção",
            ),
            "est_alt_zero" => self.studio_view(
                Some(CameraView::Top),
                false,
                "Perspectiva · Topo · Alt+0 alterna a projeção",
            ),
            "est_disc_dragged" => {
                let camera = &self.editor.camera;
                ensure(
                    camera.current_view().is_none() && camera.orthographic,
                    "Arrastar o disco deveria girar a câmera para fora da vista pronta, sem trocar a projeção",
                )?;
                ensure(
                    self.selection_before_views
                        == Some((
                            self.editor.selected.clone(),
                            self.editor.selection.ids.clone(),
                        )),
                    "O arrasto no disco não pode mudar a seleção",
                )
            }
            "est_disc_right" => {
                self.studio_view(
                    Some(CameraView::Right),
                    true,
                    "Ortográfica · Direita · Alt+0 alterna a projeção",
                )?;
                ensure(
                    self.selection_before_views
                        == Some((
                            self.editor.selected.clone(),
                            self.editor.selection.ids.clone(),
                        )),
                    "O clique no disco não pode mudar a seleção",
                )
            }
            "est_menu_perspective" => self.studio_view(
                Some(CameraView::Right),
                false,
                "Perspectiva · Direita · Alt+0 alterna a projeção",
            ),
            "est_menu_orthographic" => self.studio_view(
                Some(CameraView::Right),
                true,
                "Ortográfica · Direita · Alt+0 alterna a projeção",
            ),
            "est_menu_base" => self.studio_view(
                Some(CameraView::Bottom),
                true,
                "Ortográfica · Base · Alt+0 alterna a projeção",
            ),
            "est_backdrop_scene" => ensure(
                self.editor.view.studio_backdrop == StudioBackdrop::Scene,
                "Céu da cena deveria devolver o fundo da cena",
            ),
            "est_backdrop_scene_pixels" => {
                let (stage, _, total) = self.studio_stage_pixels("scene-backdrop.png")?;
                ensure(
                    stage * 20 < total,
                    &format!("O fundo neutro continua na tela: {stage} de {total} pixels"),
                )
            }
            "est_backdrop_neutral" => ensure(
                self.editor.view.studio_backdrop == StudioBackdrop::Neutral,
                "Neutro deveria voltar ao fundo neutro",
            ),
            "est_display_default" => {
                self.studio_display(DisplayMode::Textured, false)?;
                self.studio_view(None, false, "Perspectiva · Alt+0 alterna a projeção")
            }
            "est_texture_pixels" => {
                let seen = self.studio_display_pixels("display-texture.png")?;
                ensure(
                    seen.painted > FILLED
                        && seen.grey < STRAY
                        && seen.wire < FEW
                        && seen.edge < FEW,
                    &format!("Textura deveria mostrar só a pintura: {seen:?}"),
                )
            }
            "est_display_menu" => {
                self.studio_menu_order(&[
                    "VISTA",
                    "EXIBIÇÃO",
                    "FUNDO DO ESTÚDIO",
                    "IMAGEM DE REFERÊNCIA",
                ])?;
                ensure(
                    self.studio_shown("Arestas sobre a peça"),
                    "O menu deveria ter a caixa Arestas sobre a peça",
                )?;
                for (first, second) in [("Textura", "Sólido"), ("Sólido", "Aramado")] {
                    let rect = |label: &str| {
                        self.editor
                            .qa_icon_rect(label)
                            .ok_or_else(|| format!("O menu deveria ter o botão {label}"))
                    };
                    let (first, second) = (rect(first)?, rect(second)?);
                    ensure(
                        first.right() < second.left() && (first.top() - second.top()).abs() < 0.5,
                        "Textura, Sólido e Aramado ficam lado a lado, nessa ordem",
                    )?;
                    ensure(
                        (first.width() - second.width()).abs() < 0.5
                            && (first.height() - 26.).abs() < 0.5,
                        "Os três botões de exibição são colunas iguais, de 26 pontos de altura",
                    )?;
                }
                ensure(
                    self.studio_shown(
                        "Sólido mostra a forma sem a pintura. Aramado mostra só as arestas. Vale só no Estúdio e não muda o jogo.",
                    ),
                    "O menu deveria explicar os modos de exibição",
                )?;
                ensure(
                    self.studio_shown(REFERENCE_NO_VIEW) && !self.studio_shows("Vai aparecer"),
                    "Fora de uma vista pronta o menu pede para escolher uma vista",
                )?;
                // Without a ready-made view there is nowhere to put a picture.
                let path = self.studio_file("referencia.png")?;
                ensure(
                    self.editor.qa_reference_image(&path).is_err(),
                    "Fora de uma vista pronta nenhuma imagem deveria ser posta",
                )
            }
            "est_solid" => {
                self.studio_display(DisplayMode::Solid, false)?;
                self.studio_view(
                    None,
                    false,
                    "Perspectiva · Sólido · Alt+0 alterna a projeção",
                )
            }
            "est_solid_pixels" | "est_edges_off_pixels" => {
                let seen = self.studio_display_pixels(if label == "est_solid_pixels" {
                    "display-solid.png"
                } else {
                    "display-solid-plain.png"
                })?;
                ensure(
                    seen.grey > FILLED
                        && seen.painted < STRAY
                        && seen.wire < FEW
                        && seen.edge < FEW,
                    &format!(
                        "Sólido deveria mostrar a forma em cinza, sem pintura nem arestas: {seen:?}"
                    ),
                )
            }
            "est_wire" => {
                self.studio_display(DisplayMode::Wireframe, false)?;
                self.studio_view(
                    None,
                    false,
                    "Perspectiva · Aramado · Alt+0 alterna a projeção",
                )
            }
            "est_wire_pixels" => {
                let seen = self.studio_display_pixels("display-wire.png")?;
                ensure(
                    seen.wire > LINES
                        && seen.painted < STRAY
                        && seen.grey < STRAY
                        && seen.edge < FEW,
                    &format!("Aramado deveria mostrar só as arestas claras: {seen:?}"),
                )
            }
            // The box is marked and locked in Aramado: a click leaves the choice as it was.
            "est_edges_locked" => self.studio_display(DisplayMode::Wireframe, false),
            "est_edges_on" => self.studio_display(DisplayMode::Solid, true),
            "est_edges_pixels" => {
                let seen = self.studio_display_pixels("display-solid-edges.png")?;
                ensure(
                    seen.edge > LINES && seen.grey > FILLED && seen.wire < FEW,
                    &format!(
                        "As arestas escuras deveriam aparecer sobre a peça em Sólido: {seen:?}"
                    ),
                )
            }
            // The cube and the cone: one list of edges each, however many frames went by and
            // whichever mode drew them.
            "est_edges_cached" => {
                let uploads = self.editor.renderer.stats().edge_uploads;
                ensure(
                    uploads == 2,
                    &format!("As arestas das duas peças deveriam ser montadas uma vez: {uploads}"),
                )
            }
            "est_texture_edges" => self.studio_display(DisplayMode::Textured, true),
            "est_texture_edges_pixels" => {
                let seen = self.studio_display_pixels("display-texture-edges.png")?;
                ensure(
                    seen.edge > LINES && seen.painted > FILLED && seen.wire < FEW,
                    &format!("As arestas escuras deveriam aparecer sobre a pintura: {seen:?}"),
                )
            }
            "est_edges_off" => self.studio_display(DisplayMode::Solid, false),
            "est_chip_front_solid" => {
                self.studio_display(DisplayMode::Solid, false)?;
                self.studio_view(
                    Some(CameraView::Front),
                    true,
                    "Ortográfica · Frente · Sólido · Alt+0 alterna a projeção",
                )
            }
            "est_reference_empty" | "est_reference_empty_right" => {
                let line = if label == "est_reference_empty" {
                    "Vai aparecer na vista Frente."
                } else {
                    "Vai aparecer na vista Direita."
                };
                ensure(
                    self.studio_shown("Escolher imagem…") && self.studio_shown(line),
                    &format!("O menu deveria oferecer Escolher imagem… e dizer: {line}"),
                )?;
                ensure(
                    self.studio_shown(REFERENCE_HINT) && !self.studio_shown(REFERENCE_NO_VIEW),
                    "O menu deveria explicar a imagem de referência",
                )?;
                ensure(
                    !self.studio_shown("Remover") && !self.studio_shown("Opacidade"),
                    "Sem imagem na vista não há o que mostrar, esmaecer ou remover",
                )
            }
            "est_reference_refused" => {
                let path = self.studio_file("anotacoes.png")?;
                self.editor.qa_reference_image(&path)?;
                ensure(
                    self.editor.qa_reference(CameraView::Front).is_none(),
                    "Um arquivo que não é PNG não vira imagem de referência",
                )?;
                ensure(
                    self.editor
                        .console
                        .messages
                        .last()
                        .is_some_and(|m| m.starts_with("Imagem de referência: PNG inválido")),
                    "A recusa deveria dizer que o PNG é inválido",
                )
            }
            "est_reference_choose" => {
                let path = self.studio_file("referencia.png")?;
                let project = self.editor.state.project.clone();
                let undo = self.editor.qa_mesh_info().3;
                self.editor.qa_reference_image(&path)?;
                // The picture belongs to the session: the project and its undo never see it.
                ensure(
                    self.editor.state.project == project && self.editor.qa_mesh_info().3 == undo,
                    "A imagem de referência não pode mudar o projeto nem o histórico",
                )
            }
            "est_reference_shown" => {
                self.studio_reference(60, true)?;
                let (plane, ..) = self
                    .editor
                    .qa_reference(CameraView::Front)
                    .ok_or("A vista Frente deveria ter a imagem")?;
                let focus = self.editor.studio.focus.clone().ok_or("Estúdio vazio")?;
                let bounds = oxy_render::offscreen::framed_bounds(self.editor.scene(), &[focus])?;
                let center = (bounds.min + bounds.max) * 0.5;
                // The picture is square: both its sides are 1.2 times the taller side of the piece.
                let side = oxy_render::seen_side(CameraView::Front, bounds.min, bounds.max) * 1.2;
                ensure(
                    plane.center.abs_diff_eq(center, 1e-4)
                        && plane.right.abs_diff_eq(glam::Vec3::X * side * 0.5, 1e-4)
                        && plane.up.abs_diff_eq(glam::Vec3::Y * side * 0.5, 1e-4),
                    &format!(
                        "A imagem deveria ficar em volta da peça, 1,2 vez o lado maior: {plane:?}"
                    ),
                )
            }
            "est_reference_pixels_60" => self.studio_reference_pixels("reference-60.png", Some(60)),
            "est_reference_menu" => {
                self.studio_menu_order(&["IMAGEM DE REFERÊNCIA", "Opacidade", "Trocar imagem…"])?;
                for text in [
                    "referencia.png",
                    "aparece na vista Frente",
                    "Mostrar",
                    "60%",
                    "Remover",
                    REFERENCE_HINT,
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O menu da imagem deveria mostrar: {text}"),
                    )?;
                }
                ensure(
                    !self.studio_shown("Escolher imagem…"),
                    "Com imagem na vista, o botão é Trocar imagem…",
                )
            }
            // The person drags the slider from 60% to 30%; the menu stays open under the drag.
            "est_reference_opacity_drag" => {
                let slider = self
                    .editor
                    .qa_icon_rect("Opacidade da imagem de referência")
                    .ok_or("O controle de opacidade não foi desenhado")?;
                // egui's handle rides inside the track, its radius from each end.
                let radius = slider.height() / 2.5;
                let at = |percent: f32| {
                    Pos2::new(
                        egui::lerp(
                            (slider.left() + radius)..=(slider.right() - radius),
                            (percent - 10.) / 90.,
                        ),
                        slider.center().y,
                    )
                };
                self.drag(at(60.), at(30.));
                Ok(())
            }
            "est_reference_opacity_30" => {
                self.studio_reference(30, true)?;
                ensure(
                    self.studio_shown("30%") && self.studio_shown("Opacidade"),
                    "O menu deveria continuar aberto, com a opacidade em 30%",
                )
            }
            "est_reference_pixels_30" => self.studio_reference_pixels("reference-30.png", Some(30)),
            // The view is the angles: the picture stays with perspective on.
            "est_reference_perspective" => {
                self.studio_reference(30, true)?;
                ensure(
                    self.editor.camera.current_view() == Some(CameraView::Front)
                        && !self.editor.camera.orthographic,
                    "Alt+0 deveria manter a vista Frente, em perspectiva",
                )
            }
            "est_reference_pixels_perspective" => {
                self.studio_reference_pixels("reference-perspective.png", Some(30))
            }
            "est_reference_other_view" => {
                ensure(
                    self.editor.camera.current_view() == Some(CameraView::Right),
                    "Alt+3 deveria levar à vista Direita",
                )?;
                ensure(
                    self.editor.qa_reference(CameraView::Front).is_some()
                        && self.editor.qa_reference(CameraView::Right).is_none(),
                    "A imagem é da vista Frente, e continua lá",
                )?;
                self.studio_reference_pixels("reference-other-view.png", None)
            }
            "est_reference_hidden" => {
                self.studio_reference(30, false)?;
                self.studio_reference_pixels("reference-hidden.png", None)
            }
            "est_reference_visible" => self.studio_reference(30, true),
            // Through the wireframe the whole picture shows, the light edges over it.
            "est_reference_wire_pixels" => {
                self.studio_reference_pixels("reference-wire.png", Some(30))?;
                let seen = self.studio_display_pixels("reference-wire.png")?;
                ensure(
                    seen.wire > LINES,
                    &format!("O Aramado deveria continuar sobre a imagem: {seen:?}"),
                )
            }
            "est_reference_removed" => {
                ensure(
                    CameraView::ALL
                        .iter()
                        .all(|view| self.editor.qa_reference(*view).is_none()),
                    "Remover deveria tirar a imagem da vista",
                )?;
                ensure(
                    self.editor.renderer.reference.is_none(),
                    "Nenhuma imagem deveria sobrar no renderizador",
                )?;
                self.studio_reference_pixels("reference-removed.png", None)
            }
            // Aramado and its picture stay in the Studio: the Scene draws the piece as ever.
            "est_scene_untouched" => {
                ensure(
                    self.editor.tab == crate::app::Tab::Scene
                        && self.editor.view.studio_display == DisplayMode::Wireframe,
                    "A Cena deveria estar aberta, com o Estúdio ainda em Aramado",
                )?;
                ensure(
                    self.editor.renderer.display == oxy_render::Display::default()
                        && self.editor.renderer.reference.is_none(),
                    "O renderizador não pode guardar a exibição do Estúdio",
                )?;
                // Far from the piece and under the sky, whose clouds come near the light of the
                // edges: what tells the modes apart here is the painting on the faces.
                let seen = self.studio_display_pixels("scene-untouched.png")?;
                ensure(
                    seen.painted > SCENE_PIECE,
                    &format!("A Cena deveria mostrar a peça pintada: {seen:?}"),
                )?;
                self.studio_reference_pixels("scene-untouched.png", None)
            }
            _ => self.check_studio_painting(label),
        }
    }
    /// The image of the selected piece's texture before the step being checked (`est_paint_mark`)
    /// and now.
    fn paint_images(&self) -> Result<(&PaintImage, &PaintImage), String> {
        let selected = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
        let entity = self.editor.scene().entity(selected).ok_or("Peça ausente")?;
        let texture = entity.material.texture.as_ref().ok_or("Textura ausente")?;
        let before = self
            .before_paint
            .as_ref()
            .ok_or("Marca de pintura ausente")?;
        Ok((
            before
                .images
                .get(texture)
                .ok_or("Pixels de antes ausentes")?,
            self.studio_pixels()?,
        ))
    }
    /// Since `est_paint_mark` the pixels from 83, 56 to 122, 119 were copied, pasted and taken to
    /// `at`, as the core does it. `landed` is whether the image has them; else they float, only
    /// on the screen, with no hole.
    fn piece_pasted(&self, at: [i64; 2], landed: bool) -> Result<(), String> {
        use oxy_core::painting::{PasteMode, PixelBox, PixelPiece};
        let (before, now) = self.paint_images()?;
        let piece = PixelPiece::take(before, PixelBox::new([83, 56], [122, 119]), None)?;
        let mut expected = before.clone();
        piece.paste(&mut expected, at, PasteMode::Over, None)?;
        let paint = self.editor.qa_paint();
        let undo = self.editor.qa_mesh_info().3;
        let area = piece.placed(at, now.size()).map(|a| [a.min(), a.max()]);
        ensure(
            paint.area == area,
            &format!(
                "A área deveria ficar em volta do pedaço colado: {:?}",
                paint.area
            ),
        )?;
        if landed {
            return ensure(
                expected != *before
                    && expected == *now
                    && undo == self.undo_mark + 1
                    && paint.piece.is_none(),
                "Enter deveria pousar o pedaço colado, pixel a pixel, num passo",
            );
        }
        ensure(
            before == now && undo == self.undo_mark,
            "Enquanto o pedaço colado flutua, a imagem e o desfazer não podem mudar",
        )?;
        ensure(
            paint.piece == Some((at, [40, 64], false)),
            &format!("Pedaço colado: {:?}; esperado em {at:?}", paint.piece),
        )?;
        let selected = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
        let entity = self.editor.scene().entity(selected).ok_or("Peça ausente")?;
        let texture = entity.material.texture.as_ref().ok_or("Textura ausente")?;
        ensure(
            self.editor.shown_image(texture) == Some(&expected),
            "A tela deveria mostrar o pedaço colado, sem buraco",
        )?;
        let status = [
            "Pedaço colado · 40 × 64 px",
            "arraste até o lugar · Enter pousa · Esc desiste",
        ];
        ensure(
            status.iter().all(|text| self.studio_shows(text)),
            "A linha de status deveria dizer o tamanho do pedaço colado e o que fazer com ele",
        )
    }
    /// Since `est_paint_mark` a horizontal stroke of the Carimbo, 4 pixels of radius, went from
    /// the pixel `from` to `to`, its first point copying `source`: every pixel that changed is
    /// the one as far from it as `source` is from `from`, and so is all the middle of the stroke.
    fn stamp_copied(
        &self,
        from: [u32; 2],
        to: [u32; 2],
        source: [u32; 2],
        steps: usize,
    ) -> Result<(), String> {
        let (before, now) = self.paint_images()?;
        let inside =
            oxy_core::painting::PixelBox::new([from[0] - 4, from[1] - 4], [to[0] + 4, to[1] + 4]);
        let offset = [0, 1].map(|axis: usize| i64::from(source[axis]) - i64::from(from[axis]));
        for y in 0..now.height {
            for x in 0..now.width {
                let pixel = now.pixel(x, y);
                let middle = (from[0]..=to[0]).contains(&x) && y.abs_diff(from[1]) <= 3;
                if pixel == before.pixel(x, y) && !middle {
                    continue;
                }
                ensure(
                    inside.contains(x, y),
                    &format!("O carimbo mudou o pixel {x}, {y}, fora do traço"),
                )?;
                let [sx, sy] =
                    [(x, offset[0]), (y, offset[1])].map(|(at, by)| (i64::from(at) + by) as u32);
                ensure(
                    pixel == before.pixel(sx, sy),
                    &format!("O pixel {x}, {y} deveria ser a cópia de {sx}, {sy}"),
                )?;
            }
        }
        let undo = self.editor.qa_mesh_info().3;
        ensure(
            before != now && undo == self.undo_mark + steps,
            &format!("Esperados {steps} passos de desfazer pelo carimbo, e pixels mudados"),
        )
    }
    /// Since `est_paint_mark` the image got the outline of an ellipse of 2 pixels from the
    /// pixel 40, 40 to `end`, as the core draws it, and the undo got `steps`.
    fn shape_drawn(&self, end: [u32; 2], steps: usize) -> Result<(), String> {
        use oxy_core::painting::{PixelBox, Shape, ShapeKind};
        let (before, now) = self.paint_images()?;
        let mut expected = before.clone();
        let shape = Shape {
            kind: ShapeKind::Ellipse,
            area: PixelBox::new([40, 40], end),
            outline: Some(2),
        };
        expected.shape(&shape, self.editor.qa_paint().color, 1., None)?;
        ensure(
            expected != *before && expected == *now,
            "A imagem deveria ter o contorno da elipse, pixel a pixel",
        )?;
        let undo = self.editor.qa_mesh_info().3;
        ensure(
            undo == self.undo_mark + steps,
            &format!("Esperados {steps} passos de desfazer pela forma"),
        )
    }
    /// Since `est_paint_mark` the pixels of the area 40, 40 to 103, 79 were lifted, turned this
    /// many quarters and taken to `at`, as the core does it. `landed` is whether the image has
    /// them; else they float, only on the screen.
    fn piece_moved(&self, at: [i64; 2], quarters: u32, landed: bool) -> Result<(), String> {
        use oxy_core::painting::{PasteMode, PixelBox, PixelPiece};
        let (before, now) = self.paint_images()?;
        let mut piece = PixelPiece::take(before, PixelBox::new([40, 40], [103, 79]), None)?;
        let mut expected = before.clone();
        piece.clear_origin(&mut expected, None)?;
        piece.turn(quarters);
        piece.paste(&mut expected, at, PasteMode::Moved, None)?;
        let paint = self.editor.qa_paint();
        let undo = self.editor.qa_mesh_info().3;
        if landed {
            let area = piece.placed(at, now.size()).map(|a| [a.min(), a.max()]);
            return ensure(
                expected != *before
                    && expected == *now
                    && undo == self.undo_mark + 1
                    && paint.piece.is_none()
                    && paint.area == area,
                "Enter deveria colar o pedaço, pixel a pixel, num passo, com a área em volta dele",
            );
        }
        ensure(
            before == now && undo == self.undo_mark,
            "Enquanto o pedaço flutua, a imagem e o desfazer não podem mudar",
        )?;
        ensure(
            paint.piece == Some((at, piece.size(), true)),
            &format!("Pedaço: {:?}; esperado em {at:?}", paint.piece),
        )?;
        let selected = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
        let entity = self.editor.scene().entity(selected).ok_or("Peça ausente")?;
        let texture = entity.material.texture.as_ref().ok_or("Textura ausente")?;
        ensure(
            self.editor.shown_image(texture) == Some(&expected),
            "A tela deveria mostrar o buraco e o pedaço onde ele está",
        )?;
        let [width, height] = piece.size();
        let status = [
            &format!("Pedaço flutuando · {width} × {height} px"),
            "Enter pousa · Esc desiste",
        ];
        ensure(
            status.iter().all(|text| self.studio_shows(text)),
            "A linha de status deveria dizer o tamanho do pedaço e como terminar",
        )
    }
    /// The texture is the one `est_paint_mark` kept with the gradient of the flow over the near
    /// face, pixel by pixel, the other faces as they were, and `steps` steps of the undo more.
    fn gradient_drawn(&self, bands: Option<u32>, steps: usize) -> Result<(), String> {
        let (_, near) = self.paint_faces.ok_or("Faces de teste ausentes")?;
        let mesh = self.studio_mesh()?;
        let [from, to] = gradient_ends(mesh.face(near).ok_or("Face ausente")?);
        let (before, now) = self.paint_images()?;
        let mask = oxy_core::painting::mask::face_mask(mesh, &[near], [now.width, now.height])?;
        let paint = self.editor.qa_paint();
        let gradient = oxy_core::painting::Gradient {
            from,
            to,
            colors: [paint.color, paint.second],
            opacity: 1.,
            bands,
        };
        let mut expected = before.clone();
        expected.gradient(&gradient, Some(&mask))?;
        ensure(
            expected == *now,
            "A face deveria ter o gradiente, pixel a pixel, e as outras nada dele",
        )?;
        self.paint_changed(steps, Some(&mask), None)?;
        let mut colors: Vec<[u8; 4]> = mask.pixels().map(|[x, y]| now.pixel(x, y)).collect();
        colors.sort_unstable();
        colors.dedup();
        let right = match bands {
            Some(bands) => colors.len() == bands as usize,
            None => colors.len() > 16,
        };
        ensure(
            right,
            &format!("Cores na face com {bands:?} faixas: {}", colors.len()),
        )
    }
    /// One step of the undo since `est_paint_mark` changed pixels of the texture, all of them
    /// inside `mask` when there is one; `whole` asks that every pixel of the mask is `color` now.
    fn paint_changed(
        &self,
        steps: usize,
        mask: Option<&oxy_core::painting::PixelMask>,
        whole: Option<[u8; 4]>,
    ) -> Result<(), String> {
        let undo = self.editor.qa_mesh_info().3;
        ensure(
            undo == self.undo_mark + steps,
            &format!(
                "Esperados {steps} passos de desfazer desde a marca {}: há {undo}",
                self.undo_mark
            ),
        )?;
        let (before, now) = self.paint_images()?;
        ensure(
            (before.width, before.height) == (now.width, now.height),
            "A textura não deveria mudar de tamanho",
        )?;
        let mut changed = 0;
        for y in 0..now.height {
            for x in 0..now.width {
                let inside = mask.is_none_or(|mask| mask.contains(x, y));
                if now.pixel(x, y) != before.pixel(x, y) {
                    changed += 1;
                    ensure(
                        inside,
                        &format!("O pixel {x}, {y} mudou fora do lugar escolhido"),
                    )?;
                }
                if let Some(color) = whole
                    && inside
                {
                    ensure(
                        now.pixel(x, y) == color,
                        &format!("O pixel {x}, {y} não ficou da cor pedida"),
                    )?;
                }
            }
        }
        ensure(changed > 0, "Nenhum pixel mudou")
    }
    /// The piece in the capture `after`, with the area marked, against the same view in
    /// `before`, without one: the same colour where it shows the pixels of the area, and 35%
    /// darker where it shows the others.
    fn area_on_piece(&self, before: &str, after: &str) -> Result<(), String> {
        let [first, last] = self.editor.qa_paint().area.ok_or("Área ausente")?;
        let area = oxy_core::painting::PixelBox::new(first, last);
        let texture = self.studio_pixels()?;
        let viewport = self.surface.native_viewport.ok_or("Viewport ausente")?;
        let open = |name: &str| {
            let image = image::open(self.output.join(name)).map_err(|error| error.to_string())?;
            Ok::<_, String>(image.to_rgb8())
        };
        let (before, after) = (open(before)?, open(after)?);
        let scene = self.editor.view_scene();
        let size = [viewport.width() as u32, viewport.height() as u32];
        // Inside and outside: the points seen, and those with the right colour.
        let mut seen = [[0; 2]; 2];
        for y in (2..size[1]).step_by(4) {
            for x in (2..size[0]).step_by(4) {
                let at = [x as f32, y as f32];
                let Some(hit) = oxy_render::pick(&scene, &self.editor.camera, size, at) else {
                    continue;
                };
                let [u, v] = texture.uv_pixel(hit.uv);
                // Two pixels of the image around the border of the area, for the rounding of the
                // window, and what is not painted are left out.
                let around = |by: i64| {
                    let grown = |v: u32, by: i64| (i64::from(v) + by).max(0) as u32;
                    (grown(area.min()[0], -by)..=grown(area.max()[0], by)).contains(&u)
                        && (grown(area.min()[1], -by)..=grown(area.max()[1], by)).contains(&v)
                };
                let inside = around(-2);
                if inside != around(2) || texture.pixel(u, v)[3] < 255 {
                    continue;
                }
                let point = (viewport.min + Vec2::from(at)) * self.surface.pixels_per_point;
                let pixel = [point.x as u32, point.y as u32];
                let [Some(was), Some(now)] =
                    [&before, &after].map(|image| image.get_pixel_checked(pixel[0], pixel[1]))
                else {
                    continue;
                };
                let expected = was.0.map(|channel| {
                    let kept = if inside { 1. } else { 0.65 };
                    (f32::from(channel) * kept).round() as u8
                });
                let count = &mut seen[usize::from(!inside)];
                count[0] += 1;
                count[1] += usize::from(near(now.0, &expected, 4));
            }
        }
        // The box of the piece and what floats over the view cover a few of them.
        ensure(
            seen.iter()
                .all(|[all, right]| *all > 30 && right * 10 >= all * 9),
            &format!(
                "Na peça, dentro da área a cor deveria ser a mesma e fora dela 35% mais escura \
                 (pontos vistos e certos, dentro e fora): {seen:?}"
            ),
        )?;
        ensure(
            self.editor.renderer.marked_area.is_none(),
            "O escurecido vale só em volta do desenho do Estúdio",
        )
    }
    /// The Pintura tab of the Studio: the options row, the two colours and the palette, the
    /// line of a Shift+click, the fill modes, the lock to the selected faces, the zoom of the
    /// texture panel, the size of the texture and the keys.
    fn check_studio_painting(&mut self, label: &str) -> Result<(), String> {
        use crate::studio::PaintTool;
        const RED: [u8; 4] = [198, 82, 63, 255];
        const CREAM: [u8; 4] = [233, 228, 212, 255];
        /// The area of the flow, 64 by 40 pixels.
        const AREA: [[u32; 2]; 2] = [[40, 40], [103, 79]];
        /// A pixel of the straight line the flow draws, where the Carimbo copies from.
        const LINE: [u32; 2] = [100, 204];
        /// Where the flow lands the pasted piece.
        const PASTED: [[u32; 2]; 2] = [[83, 160], [122, 223]];
        let mask = |[min, max]: [[u32; 2]; 2]| {
            oxy_core::painting::PixelBox::new(min, max).mask([256, 256])
        };
        let area_mask = || mask(AREA);
        let paint = self.editor.qa_paint();
        let undo = self.editor.qa_mesh_info().3;
        let palette = self.editor.state.project.palette.clone();
        let tool = |expected: PaintTool| {
            ensure(
                paint.tool == expected,
                &format!("Ferramenta {:?}, esperada {expected:?}", paint.tool),
            )
        };
        match label {
            "est_paint_mark" => {
                self.undo_mark = undo;
                self.before_paint = Some(self.editor.state.clone());
                Ok(())
            }
            "est_paint_start" => {
                tool(PaintTool::Brush)?;
                ensure(
                    paint.color == RED && paint.second == CREAM,
                    &format!("Cores iniciais: {:?} e {:?}", paint.color, paint.second),
                )?;
                ensure(
                    paint.zoom_percent == 100 && paint.fitted && palette.is_empty(),
                    "A textura começa ajustada ao painel, e o projeto sem paleta",
                )?;
                // The last option of the row may be in the Opções menu at this width: the flow
                // reaches it with the tools that have fewer options.
                for text in [
                    "Raio",
                    "Opacidade",
                    "Suavidade",
                    "Redondo",
                    "Quadrado",
                    "256 × 256 · RGBA",
                    "100%",
                    "Ajustar",
                    "Pincel · raio 7 px",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("A aba Pintura deveria mostrar: {text}"),
                    )?;
                }
                // Every tool on the first row, and the name of the one in use alone.
                let (tools, chosen) = self.editor.qa_paint_tools();
                for name in tools {
                    ensure(
                        self.editor.qa_icon_rect(name).is_some()
                            && self.studio_shown(name) == (name == chosen),
                        &format!("O seletor deveria ter {name}, com o nome só em {chosen}"),
                    )?;
                }
                ensure(
                    self.editor.qa_icon_rect("Cor do pincel").is_some()
                        && self.editor.qa_icon_rect("Imagem da textura").is_some()
                        && self.editor.qa_icon_rect("Atalhos da pintura").is_some(),
                    "A aba Pintura deveria ter as duas cores, a imagem e os atalhos",
                )
            }
            "est_colors_popup" => {
                for text in [
                    "Cor",
                    "Segunda",
                    "#E9E4D4",
                    "Trocar",
                    "PALETA DO PROJETO",
                    "+ Cor atual",
                    "Gerar da textura",
                    "Sem cores ainda.",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O popup das cores deveria mostrar: {text}"),
                    )?;
                }
                ensure(
                    self.studio_shows("Arraste para fora para tirar da paleta."),
                    "O popup deveria dizer como tirar uma cor da paleta",
                )?;
                ensure(
                    self.editor.qa_icon_rect("Transparente").is_some(),
                    "O quadro Transparente fica sempre à mão",
                )
            }
            "est_palette_added" => {
                ensure(palette == [RED], &format!("Paleta: {palette:?}"))?;
                ensure(
                    undo == self.undo_mark + 1,
                    "Guardar uma cor deveria ser um passo de desfazer",
                )?;
                ensure(
                    self.editor.qa_icon_rect("#C6523F").is_some()
                        && !self.studio_shown("Sem cores ainda."),
                    "A cor guardada deveria aparecer na paleta",
                )
            }
            "est_palette_two" => ensure(palette == [RED, CREAM], &format!("Paleta: {palette:?}")),
            "est_palette_generated" => {
                let expected = oxy_core::painting::palette::from_image(self.studio_pixels()?, 32)?;
                ensure(
                    palette == expected && palette.contains(&RED) && palette[0] == TEXTURE_BASE,
                    &format!("Paleta gerada: {palette:?}, esperada {expected:?}"),
                )?;
                ensure(
                    undo == self.undo_mark + 1,
                    "Gerar a paleta deveria ser um passo de desfazer",
                )
            }
            "est_swapped" => ensure(
                paint.color == CREAM && paint.second == RED,
                &format!("Depois de trocar: {:?} e {:?}", paint.color, paint.second),
            ),
            "est_colors_back" => ensure(
                paint.color == RED && paint.second == CREAM,
                &format!("Cores: {:?} e {:?}", paint.color, paint.second),
            ),
            "est_transparent_picked" => ensure(
                paint.color == [0; 4] && paint.second == RED,
                &format!("Cores: {:?} e {:?}", paint.color, paint.second),
            ),
            "est_brush_options" => {
                ensure(
                    paint.radius == 4. && paint.opacity == 50 && paint.square,
                    &format!("Opções do pincel: {paint:?}"),
                )?;
                ensure(
                    self.studio_shown("Pincel · raio 4 px · 50%"),
                    "O status deveria dizer o raio e a opacidade",
                )
            }
            "est_stroke" => {
                // One coat at half strength over the whole stroke, however the square overlaps.
                let mut one_coat = PaintImage::new(1, 1, TEXTURE_BASE)?;
                let brush = oxy_core::painting::Brush {
                    opacity: 0.5,
                    ..oxy_core::painting::Brush::new(1.)
                };
                one_coat.brush_with([0.5, 0.5], &brush, RED, None)?;
                let coat = one_coat.pixel(0, 0);
                let colors = self.studio_paint_colors()?;
                ensure(
                    colors.len() == 2 && colors.contains(&coat) && colors.contains(&TEXTURE_BASE),
                    &format!("A pincelada a 50% deveria deixar uma demão {coat:?}: {colors:?}"),
                )?;
                self.paint_changed(1, None, None)
            }
            "est_line" => {
                // A dot at 20% and a line to 80%, along the row at 80% of a 256 pixel image.
                let (before, now) = self.paint_images()?;
                for x in [51, 90, 128, 170, 204] {
                    ensure(
                        now.pixel(x, 204) == RED && before.pixel(x, 204) == TEXTURE_BASE,
                        &format!("A linha deveria passar pelo pixel {x}, 204"),
                    )?;
                }
                ensure(
                    now.pixel(128, 190) == before.pixel(128, 190)
                        && now.pixel(230, 204) == TEXTURE_BASE,
                    "A linha não deveria pintar longe dela",
                )?;
                // The click and the Shift+click are a step each.
                self.paint_changed(2, None, None)
            }
            "est_alt_picked" => {
                tool(PaintTool::Brush)?;
                ensure(
                    paint.color == RED,
                    &format!(
                        "Alt+clique deveria copiar a cor da linha: {:?}",
                        paint.color
                    ),
                )?;
                let (before, now) = self.paint_images()?;
                ensure(
                    before == now && undo == self.undo_mark,
                    "Alt+clique não pode pintar",
                )
            }
            "est_fill_menu" => {
                for text in [
                    "Pixels vizinhos da mesma cor",
                    "Face",
                    "Peça inteira",
                    "Toda a cor clicada",
                    "Tolerância",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O menu do Preencher deveria mostrar: {text}"),
                    )?;
                }
                ensure(
                    !self.studio_shown("Raio") && !self.studio_shown("Redondo"),
                    "Com o Preencher, as opções do pincel dão lugar ao modo",
                )
            }
            "est_face_filled" => {
                let (old, _) = self.paint_faces.ok_or("Faces de teste ausentes")?;
                ensure(paint.fill == "face", &format!("Modo: {}", paint.fill))?;
                let (_, now) = self.paint_images()?;
                let mask = oxy_core::painting::mask::face_mask(
                    self.studio_mesh()?,
                    &[old],
                    [now.width, now.height],
                )?;
                ensure(!mask.is_empty(), "A face deveria mostrar pixels")?;
                self.paint_changed(1, Some(&mask), Some(RED))
            }
            "est_face_selected" => {
                let (_, new) = self.paint_faces.ok_or("Faces de teste ausentes")?;
                tool(PaintTool::Select)?;
                let components = self.editor.mesh_components();
                ensure(
                    components.mode == Mode::Face && components.ids == [new],
                    &format!("Seleção: {components:?}"),
                )
            }
            "est_lock_on" => {
                ensure(paint.face_lock, "A trava deveria estar ligada")?;
                ensure(
                    self.studio_shows("nas faces selecionadas"),
                    "O status deveria dizer que a pintura fica nas faces selecionadas",
                )
            }
            "est_locked_stroke" => {
                let mask = self.editor.qa_selected_faces_mask()?;
                self.paint_changed(1, Some(&mask), None)
            }
            "est_locked_fill" => {
                ensure(paint.fill == "peça", &format!("Modo: {}", paint.fill))?;
                let mask = self.editor.qa_selected_faces_mask()?;
                self.paint_changed(1, Some(&mask), Some(CREAM))
            }
            "est_lock_off" => ensure(!paint.face_lock, "A trava deveria estar desligada"),
            "est_zoomed" => {
                ensure(
                    paint.zoom_percent > 100 && !paint.fitted,
                    &format!("Zoom depois da roda: {}%", paint.zoom_percent),
                )?;
                ensure(
                    self.studio_shown(&format!("{}%", paint.zoom_percent)),
                    "O cabeçalho deveria mostrar o zoom",
                )
            }
            "est_fitted" => ensure(
                paint.zoom_percent == 100 && paint.fitted && self.studio_shown("100%"),
                &format!("Ajustar deveria voltar a 100%: {}%", paint.zoom_percent),
            ),
            "est_zoom_200" => ensure(
                paint.zoom_percent == 200 && self.studio_shown("200%"),
                &format!("O botão + deveria ir a 200%: {}%", paint.zoom_percent),
            ),
            "est_zoom_dot" => {
                // At 200% around the middle of the panel, the image starts half a panel before
                // its corner and is twice the size that fits.
                let area = self
                    .editor
                    .qa_icon_rect("Imagem da textura")
                    .ok_or("Painel da textura ausente")?;
                let (_, now) = self.paint_images()?;
                let fitted = area.width().min(area.height());
                let clicked = area.min + Vec2::new(0.5, 0.25) * area.size();
                let corner = area.min - area.size() * 0.5;
                let uv = (clicked - corner) / (2. * fitted);
                ensure(
                    uv.x < 1. && uv.y < 1.,
                    &format!("O clique deveria cair na imagem: {uv:?}"),
                )?;
                let [x, y] = now.uv_pixel([uv.x, uv.y]);
                let (before, now) = self.paint_images()?;
                ensure(
                    now.pixel(x, y) == RED && before.pixel(x, y) != RED,
                    &format!("Com o zoom, o clique deveria pintar o pixel {x}, {y}"),
                )?;
                self.paint_changed(1, None, None)
            }
            "est_tool_eraser" => tool(PaintTool::Eraser),
            "est_tool_fill" => tool(PaintTool::Fill),
            "est_tool_shapes" => {
                tool(PaintTool::Shapes)?;
                for text in ["Retângulo", "Elipse", "Cheia", "Contorno", "Espessura"] {
                    ensure(
                        self.studio_shown(text),
                        &format!("A linha de opções de Formas deveria mostrar: {text}"),
                    )?;
                }
                ensure(
                    self.studio_shows("Formas · retângulo"),
                    "A linha de status deveria dizer Formas · retângulo",
                )
            }
            "est_shape_held" => {
                ensure(
                    paint.ellipse && paint.outline == Some(2),
                    "Elipse e Contorno deveriam estar escolhidos, com 2 px",
                )?;
                ensure(
                    paint.dragging == Some([64, 40]),
                    &format!("A elipse deveria ter 64 × 40 px: {:?}", paint.dragging),
                )?;
                for text in ["Formas · elipse · 64 × 40 px", "Esc desiste"] {
                    ensure(
                        self.studio_shows(text),
                        &format!("Durante o arraste, a linha de status deveria dizer: {text}"),
                    )?;
                }
                // The image already shows it, and no step of the undo has it yet.
                self.shape_drawn([103, 79], 0)
            }
            "est_shape_none" => {
                let (before, now) = self.paint_images()?;
                ensure(
                    paint.dragging.is_none() && before == now && undo == self.undo_mark,
                    "O que foi desistido ou desfeito deveria deixar a imagem e o desfazer como antes",
                )
            }
            // Shift: a circle from the same corner, as wide as the longer side of the drag.
            "est_shape_circle" => {
                ensure(paint.dragging.is_none(), "Soltar deveria terminar a forma")?;
                self.shape_drawn([103, 103], 1)
            }
            "est_stamp_none" => {
                tool(PaintTool::Stamp)?;
                for text in [
                    "Raio",
                    "Opacidade",
                    "Suavidade",
                    "Redondo",
                    "Quadrado",
                    "Alinhado",
                    "Fixo",
                    "Só nas faces selecionadas",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("A linha de opções do Carimbo deveria mostrar: {text}"),
                    )?;
                }
                ensure(
                    !self.studio_shown("Opções") && !self.studio_shown("#C6523F"),
                    "Em 1440, as opções do Carimbo deveriam caber todas, sem o nome da cor",
                )?;
                ensure(
                    paint.origin.is_none() && !paint.stamp_fixed,
                    "O Carimbo deveria começar sem origem e em Alinhado",
                )?;
                for text in ["Carimbo · sem origem", "Ctrl+clique marca de onde copiar"] {
                    ensure(
                        self.studio_shows(text),
                        &format!("Sem origem, a linha de status deveria dizer: {text}"),
                    )?;
                }
                let (before, now) = self.paint_images()?;
                ensure(
                    before == now && undo == self.undo_mark,
                    "Sem origem, o Carimbo não deveria pintar nem deixar passo",
                )
            }
            "est_stamp_marked" => {
                ensure(
                    paint.origin == Some(LINE),
                    &format!("A origem deveria ser o pixel clicado: {:?}", paint.origin),
                )?;
                for text in ["Carimbo · raio 4 px", "Ctrl+clique muda a origem"] {
                    ensure(
                        self.studio_shows(text),
                        &format!("Com origem, a linha de status deveria dizer: {text}"),
                    )?;
                }
                let (before, now) = self.paint_images()?;
                ensure(
                    now.pixel(LINE[0], LINE[1]) == RED && before == now && undo == self.undo_mark,
                    "Marcar a origem não deveria pintar nem deixar passo",
                )
            }
            "est_stamp_held" => self.stamp_copied([100, 60], [140, 60], LINE, 0),
            "est_stamp_first" => self.stamp_copied([100, 60], [140, 60], LINE, 1),
            // As far from its source as the first stroke was from the mark.
            "est_stamp_aligned" => self.stamp_copied([152, 58], [182, 58], [152, 202], 1),
            "est_stamp_fixed" => {
                ensure(paint.stamp_fixed, "Fixo deveria estar escolhido")?;
                self.stamp_copied([150, 100], [180, 100], LINE, 1)
            }
            "est_stamp_on_piece" => {
                let at = self.component_point([0.; 3])?;
                let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
                let size = [rect.width() as u32, rect.height() as u32];
                let at = [at.x - rect.min.x, at.y - rect.min.y];
                let hit = oxy_render::pick(self.editor.scene(), &self.editor.camera, size, at)
                    .ok_or("O meio da peça deveria estar na vista")?;
                let [x, y] = self.studio_pixels()?.uv_pixel(hit.uv);
                // The size of the view in whole pixels may move the ray by a pixel.
                ensure(
                    paint
                        .origin
                        .is_some_and(|at| at[0].abs_diff(x) <= 1 && at[1].abs_diff(y) <= 1),
                    &format!(
                        "Ctrl+clique na peça deveria marcar o pixel {x}, {y}: {:?}",
                        paint.origin
                    ),
                )
            }
            // The first point of a stroke on the piece copies the red line.
            "est_stamp_piece_held" | "est_stamp_piece" => {
                let steps = usize::from(label == "est_stamp_piece");
                self.paint_changed(steps, None, None)?;
                let (before, now) = self.paint_images()?;
                let copied = (0..now.height).any(|y| {
                    (0..now.width).any(|x| now.pixel(x, y) == RED && before.pixel(x, y) != RED)
                });
                ensure(copied, "O traço na peça deveria copiar o pixel marcado")
            }
            "est_tool_gradient" => {
                tool(PaintTool::Gradient)?;
                for text in GRADIENT_OPTIONS {
                    ensure(
                        self.studio_shown(text),
                        &format!("A linha de opções do Gradiente deveria mostrar: {text}"),
                    )?;
                }
                ensure(
                    !self.studio_shown("Opções"),
                    "Em 1440, as opções do Gradiente deveriam caber todas na linha",
                )?;
                ensure(
                    !paint.fade && paint.bands.is_none() && !paint.whole_piece,
                    "O Gradiente deveria começar até a segunda cor, sem faixas e na face",
                )?;
                ensure(
                    self.studio_shows("Gradiente · até a segunda cor"),
                    "A linha de status deveria dizer Gradiente · até a segunda cor",
                )
            }
            "est_gradient_colors" => ensure(
                paint.color == RED && paint.second == TEXTURE_BASE,
                &format!("Cores do gradiente: {:?} e {:?}", paint.color, paint.second),
            ),
            // The image already shows it, and no step of the undo has it yet.
            "est_gradient_held" => {
                ensure(
                    paint.dragging.is_some(),
                    "O gradiente deveria estar em curso",
                )?;
                ensure(
                    self.studio_shows("solte para pintar"),
                    "Durante o arraste, a linha de status deveria dizer: solte para pintar",
                )?;
                self.gradient_drawn(None, 0)
            }
            "est_gradient_face" => {
                ensure(
                    paint.dragging.is_none(),
                    "Soltar deveria terminar o gradiente",
                )?;
                self.gradient_drawn(None, 1)
            }
            "est_gradient_bands" => {
                ensure(
                    self.studio_shows("Gradiente · até a segunda cor · 4 faixas"),
                    "A linha de status deveria dizer as 4 faixas",
                )?;
                self.gradient_drawn(Some(4), 1)
            }
            "est_gradient_narrow" => {
                tool(PaintTool::Gradient)?;
                ensure(
                    self.studio_shown("Opções") && !self.studio_shown("Só nas faces selecionadas"),
                    "Em 920, as opções que não cabem deveriam ir para o menu Opções",
                )
            }
            // On the row or in the open menu, every option is at hand.
            "est_gradient_menu" => {
                for text in GRADIENT_OPTIONS {
                    ensure(
                        self.studio_shown(text),
                        &format!("Com o menu Opções aberto, deveria aparecer: {text}"),
                    )?;
                }
                Ok(())
            }
            "est_tool_area" => {
                tool(PaintTool::Area)?;
                ensure(
                    paint.area.is_none()
                        && self.studio_shown("Apagar")
                        && self.studio_shows("arraste na textura para marcar um retângulo"),
                    "Selecionar área deveria começar sem área, com Apagar e a dica do arraste",
                )
            }
            "est_area_held" => {
                ensure(
                    paint.area.is_none() && paint.dragging == Some([64, 40]),
                    &format!("O retângulo deveria ter 64 × 40 px: {:?}", paint.dragging),
                )?;
                ensure(
                    self.studio_shows("solte para marcar"),
                    "Durante o arraste, a linha de status deveria dizer: solte para marcar",
                )
            }
            // Marked, and nothing to undo nor to save.
            "est_area_marked" => {
                ensure(
                    paint.area == Some(AREA) && paint.dragging.is_none(),
                    &format!("Área marcada: {:?}", paint.area),
                )?;
                let (before, now) = self.paint_images()?;
                ensure(
                    before == now && undo == self.undo_mark,
                    "Marcar uma área não muda a imagem nem o desfazer",
                )?;
                let status = [
                    "Seleção de área · 64 × 40 px",
                    "arraste por dentro para mover · Esc solta",
                ];
                ensure(
                    paint.tool != PaintTool::Area || status.iter().all(|t| self.studio_shows(t)),
                    "A linha de status deveria dizer o tamanho da área e o que fazer com ela",
                )
            }
            "est_area_on_piece" => {
                self.area_on_piece("pintura-area-antes.png", "pintura-area-marcada.png")
            }
            // The stroke came in and went out: only the pixels inside changed.
            "est_area_stroke" => {
                tool(PaintTool::Brush)?;
                ensure(
                    self.studio_shows("na área"),
                    "A linha de status deveria dizer que o pincel está preso à área",
                )?;
                self.paint_changed(1, Some(&area_mask()?), None)
            }
            "est_area_erased" => {
                self.paint_changed(1, Some(&area_mask()?), Some([0; 4]))?;
                ensure(
                    paint.area == Some(AREA) && self.editor.selected.is_some(),
                    "Delete com uma área não pode apagar a peça nem soltar a área",
                )?;
                // The piece itself.
                self.studio_mesh().map(|_| ())
            }
            "est_piece_dragged" => self.piece_moved([70, 60], 0, false),
            "est_piece_arrows" => self.piece_moved([71, 68], 0, false),
            // 64 by 40 turned about its middle.
            "est_piece_turned" => self.piece_moved([83, 56], 1, false),
            "est_piece_landed" => self.piece_moved([83, 56], 1, true),
            // The area stays around where it landed, after the undo and after Esc.
            "est_piece_none" => {
                let (before, now) = self.paint_images()?;
                ensure(
                    paint.piece.is_none()
                        && paint.area == Some([[83, 56], [122, 119]])
                        && before == now
                        && undo == self.undo_mark,
                    &format!(
                        "A textura deveria estar como antes do pedaço, com a área: {:?}, {:?}",
                        paint.piece, paint.area
                    ),
                )
            }
            "est_piece_again" => ensure(
                paint.piece == Some(([82, 56], [40, 64], true)) && undo == self.undo_mark,
                &format!("A seta deveria levantar a área: {:?}", paint.piece),
            ),
            "est_clip_pasted" => self.piece_pasted([83, 56], false),
            "est_clip_dragged" => self.piece_pasted([83, 160], false),
            "est_clip_landed" => self.piece_pasted([83, 160], true),
            // After the undo of the landing, and after that of the cut.
            "est_clip_undone" => {
                let (before, now) = self.paint_images()?;
                ensure(
                    paint.piece.is_none()
                        && paint.area == Some(PASTED)
                        && before == now
                        && undo == self.undo_mark,
                    &format!(
                        "A textura deveria estar como antes, com a área: {:?}, {:?}",
                        paint.piece, paint.area
                    ),
                )
            }
            "est_clip_cut" => {
                self.paint_changed(1, Some(&mask(PASTED)?), Some([0; 4]))?;
                ensure(
                    paint.piece.is_none() && paint.area == Some(PASTED),
                    "Cortar não pode soltar a área",
                )?;
                // The piece itself.
                self.studio_mesh().map(|_| ())
            }
            "est_clip_button" => {
                ensure(
                    paint.piece == Some(([83, 160], [40, 64], false)),
                    &format!("O botão Colar deveria colar o cortado: {:?}", paint.piece),
                )?;
                for text in [
                    "Copiar",
                    "Cortar",
                    "Colar",
                    "Apagar",
                    "Girar 90°",
                    "Espelhar ↔",
                    "Espelhar ↕",
                    "Pousar",
                    "Desistir",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("Em 1440, a linha de opções deveria mostrar: {text}"),
                    )?;
                }
                ensure(
                    !self.studio_shown("Opções"),
                    "Em 1440, os nove botões deveriam caber na linha",
                )
            }
            "est_area_gone" => {
                let (before, now) = self.paint_images()?;
                ensure(
                    paint.area.is_none() && before == now && undo == self.undo_mark,
                    "Esc deveria só soltar a área",
                )
            }
            "est_tool_sample" => tool(PaintTool::Sample),
            "est_tool_select" => tool(PaintTool::Select),
            "est_tool_brush" => tool(PaintTool::Brush),
            "est_radius_up" => ensure(
                paint.radius == 3.,
                &format!("] deveria aumentar o raio de 2 para 3: {}", paint.radius),
            ),
            "est_radius_down" => ensure(
                paint.radius == 2.,
                &format!("[ deveria voltar o raio a 2: {}", paint.radius),
            ),
            "est_resize_open" => {
                ensure(paint.resizing, "Tamanho da textura deveria estar aberto")?;
                for text in [
                    "Tamanho da textura",
                    "Tamanho",
                    "Esticar a pintura",
                    "Mudar a área",
                    "Aplicar",
                    "Cancelar",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O diálogo deveria mostrar: {text}"),
                    )?;
                }
                ensure(
                    !self.studio_shown("Manter em"),
                    "A âncora só aparece em Mudar a área",
                )
            }
            "est_stretched" => {
                ensure(!paint.resizing, "Aplicar deveria fechar o diálogo")?;
                ensure(
                    undo == self.undo_mark + 1,
                    "Esticar a textura deveria ser um passo de desfazer",
                )?;
                let (before, now) = self.paint_images()?;
                ensure(
                    (now.width, now.height) == (512, 256),
                    &format!("Tamanho: {} × {}", now.width, now.height),
                )?;
                for y in (0..256).step_by(7) {
                    for x in (0..256).step_by(5) {
                        ensure(
                            now.pixel(2 * x, y) == before.pixel(x, y)
                                && now.pixel(2 * x + 1, y) == before.pixel(x, y),
                            &format!("O pixel {x}, {y} não foi esticado para o dobro"),
                        )?;
                    }
                }
                let before_mesh = self
                    .before_paint
                    .as_ref()
                    .and_then(|state| state.project.scenes.first())
                    .and_then(|scene| scene.entities.iter().find(|e| e.name == "Peça"))
                    .and_then(|piece| piece.mesh.as_ref())
                    .ok_or("Malha de antes ausente")?;
                ensure(
                    self.studio_mesh()? == before_mesh,
                    "Esticar não mexe nos UVs",
                )?;
                ensure(
                    self.studio_shown("512 × 256 · RGBA"),
                    "O painel deveria mostrar o tamanho novo",
                )
            }
            "est_resize_undone" => ensure(
                self.before_paint.as_ref() == Some(&self.editor.state),
                "Ctrl+Z deveria devolver os pixels e os UVs de antes, num passo só",
            ),
            "est_canvas_sentence" => ensure(
                self.studio_shown("Manter em")
                    && self.studio_shown("A pintura fica no lugar e sobra área vazia à direita.")
                    && self
                        .editor
                        .qa_icon_rect("Manter em: Canto de cima à esquerda")
                        .is_some(),
                "Mudar a área deveria mostrar a âncora e dizer onde sobra área",
            ),
            "est_canvas_grown" => {
                ensure(!paint.resizing, "Aplicar deveria fechar o diálogo")?;
                ensure(
                    undo == self.undo_mark + 1,
                    "Mudar a área deveria ser um passo de desfazer, com os UVs",
                )?;
                let (before, now) = self.paint_images()?;
                ensure(
                    (now.width, now.height) == (512, 256),
                    &format!("Tamanho: {} × {}", now.width, now.height),
                )?;
                for y in (0..256).step_by(7) {
                    for x in (0..256).step_by(5) {
                        ensure(
                            now.pixel(x, y) == before.pixel(x, y)
                                && now.pixel(256 + x, y) == [0; 4],
                            &format!("O pixel {x}, {y} saiu do lugar, ou a área nova não é vazia"),
                        )?;
                    }
                }
                // Every face shows what it showed, half as wide on the image.
                let before_mesh = self
                    .before_paint
                    .as_ref()
                    .and_then(|state| state.project.scenes.first())
                    .and_then(|scene| scene.entities.iter().find(|e| e.name == "Peça"))
                    .and_then(|piece| piece.mesh.as_ref())
                    .ok_or("Malha de antes ausente")?;
                let middle = |face: &geometry::Face| {
                    (face
                        .corners
                        .iter()
                        .map(|corner| glam::Vec2::from(corner.uv))
                        .sum::<glam::Vec2>()
                        / face.corners.len() as f32)
                        .to_array()
                };
                let mesh = self.studio_mesh()?;
                for old in &before_mesh.data().faces {
                    let new = mesh.face(old.id).ok_or("Face ausente depois do tamanho")?;
                    let (was, is) = (middle(old), middle(new));
                    ensure(
                        (is[0] - was[0] * 0.5).abs() < 1e-5 && (is[1] - was[1]).abs() < 1e-5,
                        &format!("UV da face {}: {was:?} → {is:?}", old.id),
                    )?;
                    ensure(
                        now.sample_uv(is) == before.sample_uv(was),
                        &format!("A face {} deveria mostrar os mesmos pixels", old.id),
                    )?;
                }
                Ok(())
            }
            "est_cut_asks" => {
                ensure(
                    paint.resizing,
                    "Um corte que perde pixels deixa o diálogo aberto",
                )?;
                ensure(
                    self.studio_shows("cortaria pixels que a peça mostra")
                        && self.studio_shown("Aplicar mesmo assim"),
                    "O diálogo deveria dizer o motivo e pedir a confirmação",
                )?;
                ensure(
                    self.before_paint.as_ref() == Some(&self.editor.state),
                    "Sem a confirmação nada muda",
                )
            }
            "est_resize_closed" => ensure(!paint.resizing, "Cancelar deveria fechar o diálogo"),
            _ => Err(format!("Check desconhecido: {label}")),
        }
    }
    /// The corners of `face` of the selected piece on its image, in pixels.
    fn uv_corners(&self, face: u32) -> Result<Vec<glam::Vec2>, String> {
        let image = self.studio_pixels()?;
        let scale = glam::Vec2::new(image.width as f32, image.height as f32);
        let mesh = self.studio_mesh()?;
        Ok(mesh
            .face(face)
            .ok_or("Face ausente na peça")?
            .corners
            .iter()
            .map(|corner| glam::Vec2::from(corner.uv) * scale)
            .collect())
    }
    /// The faces of the selected piece make `islands` islands, at the size they had at
    /// `est_uv_mark`, and each wall shows there the two colours it had, each in its place.
    fn uv_pipe(&self, islands: usize) -> Result<(), String> {
        use oxy_core::geometry::uv;
        let mesh = self.studio_mesh()?;
        let found = uv::islands(mesh).len();
        ensure(
            found == islands,
            &format!("A peça tem {found} ilhas, esperadas {islands}"),
        )?;
        let (before, now) = self.paint_images()?;
        let faces: Vec<u32> = mesh.data().faces.iter().map(|face| face.id).collect();
        let density = uv::texel_density(mesh, &faces, [now.width, now.height]);
        ensure(
            density.is_some_and(|density| (density - 60.).abs() < 0.01),
            &format!("As faces deveriam estar a 60 pixels por unidade: {density:?}"),
        )?;
        // Between the middle of the wall and each corner of it.
        let shown = |image: &PaintImage, corners: &[glam::Vec2]| -> Vec<[u8; 4]> {
            let middle = corners.iter().copied().sum::<glam::Vec2>() / corners.len() as f32;
            let points = corners.iter().map(|corner| (*corner + middle) / 2.);
            points
                .map(|at| image.pixel(at.x as u32, at.y as u32))
                .collect()
        };
        for face in faces {
            let (was, is) = (self.uv_corners_before(face)?, self.uv_corners(face)?);
            if was.len() == 4 {
                let (was, is) = (shown(before, &was), shown(now, &is));
                ensure(
                    was == is && was.iter().any(|color| *color != was[0]),
                    &format!("A pintura da parede {face} mudou: {was:?} → {is:?}"),
                )?;
            }
        }
        Ok(())
    }
    /// The same corners as the piece had them at `est_uv_mark`.
    fn uv_corners_before(&self, face: u32) -> Result<Vec<glam::Vec2>, String> {
        let (before, _) = self.paint_images()?;
        let scale = glam::Vec2::new(before.width as f32, before.height as f32);
        let selected = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
        let mesh = self
            .before_paint
            .as_ref()
            .and_then(|state| state.project.scenes.first())
            .and_then(|scene| scene.entity(selected))
            .and_then(|piece| piece.mesh.as_ref())
            .ok_or("Malha de antes ausente")?;
        Ok(mesh
            .face(face)
            .ok_or("Face ausente na peça de antes")?
            .corners
            .iter()
            .map(|corner| glam::Vec2::from(corner.uv) * scale)
            .collect())
    }
    /// The face of the selected cube that looks along +X, which the Studio's camera sees.
    fn uv_side_face(&self) -> Result<u32, String> {
        let mesh = self.studio_mesh()?;
        mesh.data()
            .faces
            .iter()
            .find(|face| {
                face.corners.iter().all(|corner| {
                    mesh.position(corner.vertex)
                        .is_some_and(|at| (at.x - 0.5).abs() < 1e-4)
                })
            })
            .map(|face| face.id)
            .ok_or("A peça deveria ter uma face voltada para +X".into())
    }
    /// The UV tab of the Studio: what a click selects on the image and on the piece, the drags
    /// of the box and of its handles, the keys, the card, the paint that goes along, the modes,
    /// the layouts and the warning of islands on one another.
    fn check_studio_uv(&mut self, label: &str) -> Result<(), String> {
        use crate::studio::{StudioTab, UvMode};
        const RED: [u8; 4] = [198, 82, 63, 255];
        const SMALLER: &str = "As faces ficaram menores que as outras porque a textura está cheia.";
        let uv = self.editor.qa_uv()?;
        let undo = self.editor.qa_mesh_info().3;
        let mark = self.undo_mark;
        let single = *self.uv_singles.first().ok_or("Ilhas de teste ausentes")?;
        let steps = |steps: usize| {
            ensure(
                undo == mark + steps,
                &format!("Esperados {steps} passos de desfazer desde a marca {mark}: há {undo}"),
            )
        };
        let bounds = |expected: [f32; 4], tolerance: f32| -> Result<(), String> {
            let found = uv.bounds.ok_or("Nada selecionado no UV")?;
            ensure(
                (0..4).all(|side| (found[side] - expected[side]).abs() <= tolerance),
                &format!("Limites da seleção {found:?}, esperados {expected:?}"),
            )
        };
        let mode = |expected: UvMode| {
            ensure(
                uv.mode == expected,
                &format!("Modo {:?}, esperado {expected:?}", uv.mode),
            )
        };
        let middle = |corners: &[glam::Vec2]| {
            corners.iter().copied().sum::<glam::Vec2>() / corners.len().max(1) as f32
        };
        match label {
            "est_uv_mark" => {
                self.undo_mark = undo;
                self.before_paint = Some(self.editor.state.clone());
                Ok(())
            }
            "est_uv_painted" => {
                let at = middle(&self.uv_corners(single)?);
                let image = self.studio_pixels()?;
                ensure(
                    image.pixel(at.x as u32, at.y as u32) == RED,
                    "O clique na Pintura deveria deixar um ponto vermelho no meio da face",
                )
            }
            "est_uv_start" => {
                ensure(
                    self.editor.studio.tab == StudioTab::Uv,
                    "A aba UV deveria estar aberta",
                )?;
                mode(UvMode::Island)?;
                ensure(
                    uv.snap && uv.carry && uv.faces.is_empty() && uv.overlapping == 0,
                    &format!("A aba UV começa com as duas caixas marcadas e sem seleção: {uv:?}"),
                )?;
                for text in [
                    "Modelagem",
                    "UV",
                    "Pintura",
                    "Animação",
                    "Ilha",
                    "Face",
                    "Ponto",
                    "Girar 90°",
                    "Espelhar ↔",
                    "Espelhar ↕",
                    "Auto UV",
                    "Desdobrar",
                    "Projetar da vista",
                    "Encaixar em pixels",
                    "Mover a pintura junto",
                    "256 × 256 · RGBA",
                    "100%",
                    "Ajustar",
                    "Nenhuma ilha selecionada",
                    "nada selecionado",
                    "Posição",
                    "Tamanho",
                    "Girar",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("A aba UV deveria mostrar: {text}"),
                    )?;
                }
                // Only the paint tool in use shows its name: the others answer to theirs.
                let (tools, _) = self.editor.qa_paint_tools();
                ensure(
                    !self.studio_shown("Ilhas UV")
                        && tools
                            .iter()
                            .all(|name| self.editor.qa_icon_rect(name).is_none()),
                    "A aba UV não tem a chave das ilhas nem as ferramentas de pintura",
                )?;
                for control in [
                    "UV",
                    "Ilha",
                    "Face",
                    "Ponto",
                    "Girar 90°",
                    "Espelhar ↔",
                    "Espelhar ↕",
                    "Auto UV",
                    "Desdobrar",
                    "Opções do desdobrar",
                    "Projetar da vista",
                    "Encaixar em pixels",
                    "Mover a pintura junto",
                    "Atalhos do UV",
                    "Imagem da textura",
                    "UV: posição X",
                    "UV: posição Y",
                    "UV: largura",
                    "UV: altura",
                    "UV: girar",
                ] {
                    ensure(
                        self.editor.qa_icon_rect(control).is_some(),
                        &format!("A aba UV deveria registrar o controle: {control}"),
                    )?;
                }
                Ok(())
            }
            "est_uv_island_image" => {
                mode(UvMode::Island)?;
                ensure(
                    uv.faces == [single],
                    &format!(
                        "O clique na imagem deveria selecionar a ilha: {:?}",
                        uv.faces
                    ),
                )?;
                let found = uv.bounds.ok_or("Nada selecionado no UV")?;
                ensure(
                    (found[2] - found[0] - 64.).abs() < 0.01
                        && (found[3] - found[1] - 64.).abs() < 0.01,
                    &format!("A ilha deveria ter 64 × 64 pixels: {found:?}"),
                )?;
                ensure(
                    self.studio_shown("Ilha · 64 × 64 px") && self.studio_shown("1 ilha · 1 face"),
                    "O status e o cartão deveriam dizer a ilha selecionada e o tamanho dela",
                )?;
                ensure(
                    self.editor.qa_icon_rect("Alça UV: girar").is_some()
                        && self
                            .editor
                            .qa_icon_rect("Alça UV: canto de baixo à direita")
                            .is_some()
                        && self.editor.qa_icon_rect("Alça UV: lado de cima").is_some(),
                    "A seleção deveria ter a caixa com as alças",
                )
            }
            "est_uv_island_piece" | "est_uv_face_piece" => {
                let side = self.uv_side_face()?;
                let expected = if label == "est_uv_island_piece" {
                    mode(UvMode::Island)?;
                    geometry::uv::island_of(self.studio_mesh()?, side)
                        .ok_or("Ilha da face ausente")?
                        .faces
                } else {
                    mode(UvMode::Face)?;
                    vec![side]
                };
                ensure(
                    uv.faces == expected,
                    &format!(
                        "O clique na peça deveria selecionar {expected:?}: {:?}",
                        uv.faces
                    ),
                )?;
                let components = self.editor.mesh_components();
                ensure(
                    components.mode == Mode::Face && components.ids == expected,
                    "A seleção do UV é a das faces da peça, que a Modelagem e a Pintura veem",
                )
            }
            "est_uv_moved" => {
                bounds([40., 150., 104., 214.], 0.01)?;
                steps(1)?;
                let was = middle(&self.uv_corners_before(single)?);
                let (before, now) = self.paint_images()?;
                ensure(
                    before.pixel(was.x as u32, was.y as u32) == RED
                        && now.pixel(72, 182) == RED
                        && now.pixel(was.x as u32, was.y as u32) == [0; 4],
                    "Os pixels pintados deveriam ir com a ilha, e o lugar de antes ficar vazio",
                )?;
                // The face shows what it showed: on the piece nothing moved.
                let mesh = self.studio_mesh()?;
                let face = mesh.face(single).ok_or("Face ausente")?;
                let at = face
                    .corners
                    .iter()
                    .map(|corner| glam::Vec2::from(corner.uv))
                    .sum::<glam::Vec2>()
                    / face.corners.len() as f32;
                ensure(
                    now.sample_uv(at.to_array()) == RED,
                    "A peça deveria continuar mostrando a mesma pintura",
                )
            }
            "est_uv_move_undone" | "est_uv_undone" => ensure(
                self.before_paint.as_ref() == Some(&self.editor.state),
                "Ctrl+Z deveria devolver os UVs e os pixels de antes, num passo só",
            ),
            "est_uv_nudged" => {
                bounds([41., 151., 105., 215.], 0.01)?;
                steps(3)
            }
            "est_uv_turned" => {
                // Two quarter turns of a square: the same bounds, each corner at the opposite one.
                bounds([41., 151., 105., 215.], 0.01)?;
                steps(2)?;
                let (was, is) = (self.uv_corners_before(single)?, self.uv_corners(single)?);
                let center = glam::Vec2::new(73., 183.);
                ensure(
                    was.iter()
                        .zip(&is)
                        .all(|(was, is)| is.abs_diff_eq(center * 2. - *was, 1e-3)),
                    &format!("Meia volta: {was:?} → {is:?}"),
                )
            }
            "est_uv_mirrored" => {
                // Mirrored both ways after half a turn, the island is as it was at the mark.
                steps(4)?;
                let (was, is) = (self.uv_corners_before(single)?, self.uv_corners(single)?);
                ensure(
                    was.iter()
                        .zip(&is)
                        .all(|(was, is)| is.abs_diff_eq(*was, 1e-3)),
                    &format!("Meia volta e dois espelhos: {was:?} → {is:?}"),
                )?;
                let (before, now) = self.paint_images()?;
                ensure(
                    before == now,
                    "A pintura deveria voltar ao lugar com a ilha, pixel por pixel",
                )
            }
            "est_uv_scaled" => bounds([41., 151., 121., 223.], 0.01),
            "est_uv_rotated" => {
                steps(1)?;
                // A box of 80 by 72 pixels turned 30 degrees around (81, 187).
                let (half_width, half_height) = (52.64, 51.18);
                bounds(
                    [
                        81. - half_width,
                        187. - half_height,
                        81. + half_width,
                        187. + half_height,
                    ],
                    2.,
                )
            }
            "est_uv_card" => {
                bounds([48., 151., 128., 223.], 0.01)?;
                steps(1)?;
                ensure(
                    self.studio_shown("X 48") && self.studio_shown("L 80"),
                    "O cartão deveria mostrar a posição e o tamanho novos",
                )
            }
            "est_uv_carry_off" => {
                ensure(!uv.carry, "Mover a pintura junto deveria estar desligado")
            }
            "est_uv_slid" => {
                bounds([68., 151., 148., 223.], 0.01)?;
                steps(1)?;
                let (before, now) = self.paint_images()?;
                ensure(
                    before == now,
                    "Sem Mover a pintura junto, os pixels não mudam",
                )
            }
            "est_uv_carry_on" => {
                ensure(uv.carry, "Mover a pintura junto deveria estar ligado")?;
                bounds([48., 151., 128., 223.], 0.01)
            }
            "est_uv_face_mode" | "est_uv_island_mode" => {
                mode(if label == "est_uv_face_mode" {
                    UvMode::Face
                } else {
                    UvMode::Island
                })?;
                ensure(
                    uv.faces == [single],
                    &format!("A troca de modo deveria manter a face: {:?}", uv.faces),
                )
            }
            "est_uv_point_mode" => {
                mode(UvMode::Point)?;
                ensure(
                    uv.points == 4 && uv.faces.is_empty(),
                    &format!("Os quatro pontos da face deveriam estar selecionados: {uv:?}"),
                )?;
                ensure(
                    self.studio_shown("4 pontos"),
                    "O cartão deveria contar os pontos",
                )
            }
            "est_uv_none" => ensure(
                uv.points == 0 && uv.bounds.is_none(),
                &format!("O clique na área vazia deveria limpar a seleção: {uv:?}"),
            ),
            "est_uv_point_moved" => {
                mode(UvMode::Point)?;
                steps(1)?;
                let is = self.uv_corners(single)?;
                let at = |x: f32, y: f32| {
                    is.iter()
                        .filter(|corner| corner.abs_diff_eq(glam::Vec2::new(x, y), 0.01))
                        .count()
                };
                ensure(
                    uv.points == 1 && at(54., 156.) == 1 && at(48., 151.) == 0,
                    &format!("O ponto arrastado deveria estar em 54, 156: {is:?}"),
                )?;
                ensure(
                    at(128., 151.) == 1 && at(128., 223.) == 1 && at(48., 223.) == 1,
                    &format!("Os outros três pontos não deveriam mudar: {is:?}"),
                )
            }
            "est_uv_projected" => {
                steps(1)?;
                let side = self.uv_side_face()?;
                let (was, is) = (self.uv_corners_before(side)?, self.uv_corners(side)?);
                ensure(
                    was.iter()
                        .zip(&is)
                        .any(|(was, is)| !is.abs_diff_eq(*was, 0.5)),
                    "Projetar da vista deveria dar outro mapeamento à face",
                )?;
                let (low, high) = was.iter().fold(
                    (glam::Vec2::INFINITY, glam::Vec2::NEG_INFINITY),
                    |(low, high), at| (low.min(*at), high.max(*at)),
                );
                ensure(
                    is.iter()
                        .all(|at| at.cmpge(low - 0.05).all() && at.cmple(high + 0.05).all()),
                    &format!("A face projetada deveria caber onde estava: {was:?} → {is:?}"),
                )?;
                ensure(
                    uv.overlapping == 0,
                    "A projeção não deveria pôr a face sobre outra ilha",
                )
            }
            "est_uv_overlap" => {
                ensure(
                    uv.overlapping == 2,
                    &format!("Duas ilhas deveriam estar sobrepostas: {}", uv.overlapping),
                )?;
                ensure(
                    self.studio_shows(
                        "2 ilhas ocupam os mesmos pixels: pintar numa pinta a outra.",
                    ) && self.editor.qa_icon_rect("Mostrar").is_some()
                        && self.editor.qa_icon_rect("Separar").is_some(),
                    "O aviso de sobreposição deveria aparecer com Mostrar e Separar",
                )
            }
            "est_uv_shown" => {
                mode(UvMode::Island)?;
                let mut expected = self.uv_singles[1..].to_vec();
                expected.sort_unstable();
                let mut found = uv.faces.clone();
                found.sort_unstable();
                ensure(
                    found == expected,
                    &format!("Mostrar deveria selecionar as duas ilhas: {found:?}"),
                )
            }
            "est_uv_separated" => {
                steps(1)?;
                ensure(
                    uv.overlapping == 0 && !self.studio_shows("ocupam os mesmos pixels"),
                    "Separar deveria desfazer a sobreposição e tirar o aviso",
                )?;
                // Each of the two islands is whole, in its own place, with its 64 pixels a side
                // or the shape the projection gave it.
                let sides = |corners: &[glam::Vec2]| {
                    let low = corners
                        .iter()
                        .copied()
                        .fold(glam::Vec2::INFINITY, glam::Vec2::min);
                    let high = corners
                        .iter()
                        .copied()
                        .fold(glam::Vec2::NEG_INFINITY, glam::Vec2::max);
                    high - low
                };
                for face in &self.uv_singles[1..] {
                    let (was, is) = (self.uv_corners_before(*face)?, self.uv_corners(*face)?);
                    ensure(
                        sides(&was).abs_diff_eq(sides(&is), 0.01),
                        &format!("Separar não muda a forma da ilha: {was:?} → {is:?}"),
                    )?;
                }
                Ok(())
            }
            "est_uv_full_face" => {
                mode(UvMode::Face)?;
                let selected = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
                let piece = self.editor.scene().entity(selected).ok_or("Peça ausente")?;
                ensure(
                    piece.name == "Cheia" && piece.primitive.is_some() && piece.mesh.is_none(),
                    "A segunda peça deveria ser uma forma pronta, ainda sem malha",
                )?;
                let found = uv.bounds.ok_or("Nada selecionado no UV")?;
                ensure(
                    uv.faces.len() == 1 && (found[2] - found[0] - 256. / 3.).abs() < 0.01,
                    &format!("Uma face do atlas cheio deveria estar selecionada: {uv:?}"),
                )
            }
            "est_uv_auto" => {
                steps(1)?;
                let selected = self.editor.selected.as_ref().ok_or("Seleção ausente")?;
                let piece = self.editor.scene().entity(selected).ok_or("Peça ausente")?;
                ensure(
                    piece.primitive.is_none() && piece.mesh.is_some(),
                    "A primeira edição de UV deveria converter a forma em malha, no mesmo passo",
                )?;
                let found = uv.bounds.ok_or("Nada selecionado no UV")?;
                let (width, height) = (found[2] - found[0], found[3] - found[1]);
                ensure(
                    uv.faces.len() == 1 && width < 84. && (width - height).abs() < 1.5,
                    &format!("A face deveria ficar quadrada e menor que a célula: {found:?}"),
                )?;
                ensure(
                    uv.overlapping == 0,
                    "O Auto UV não deveria pôr a face sobre outra",
                )?;
                ensure(
                    self.editor
                        .console
                        .messages
                        .iter()
                        .any(|line| line == SMALLER),
                    "O Console deveria dizer que as faces ficaram menores",
                )
            }
            "est_uv_pipe" => {
                mode(UvMode::Face)?;
                ensure(
                    uv.carry && uv.faces.len() == 10 && uv.overlapping == 0,
                    &format!("As 10 faces do Cano deveriam estar selecionadas: {uv:?}"),
                )?;
                self.uv_pipe(10)
            }
            "est_uv_unfold_menu" => {
                steps(0)?;
                for text in [
                    "DESDOBRAR",
                    "Dobra até",
                    "36°",
                    "Com Mover a pintura junto, as ilhas ficam no tamanho de hoje.",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O menu do Desdobrar deveria mostrar: {text}"),
                    )?;
                }
                let rect = |name: &str| {
                    (self.editor.qa_icon_rect(name)).ok_or(format!("Controle ausente: {name}"))
                };
                let (name, arrow) = (rect("Desdobrar")?, rect("Opções do desdobrar")?);
                let (field, first) = (rect("Dobra até")?, rect("20°")?);
                ensure(
                    name.right() == arrow.left()
                        && field.top() >= name.bottom()
                        && (first.left() - name.left() - 5.).abs() <= 1.,
                    &format!(
                        "O menu deveria abrir embaixo do botão inteiro: {name:?} {arrow:?} \
                         {field:?} {first:?}"
                    ),
                )?;
                ensure(
                    rect("Mover a pintura junto")?.right() < rect("Textura")?.left(),
                    "A linha do UV deveria caber inteira em 1440",
                )
            }
            "est_uv_angle" => {
                steps(0)?;
                ensure(
                    self.editor.unfold_angle() == 45
                        && self.editor.qa_icon_rect("Dobra até").is_none(),
                    "A sugestão deveria mudar o ângulo e fechar o menu, sem desdobrar",
                )?;
                self.uv_pipe(10)
            }
            "est_uv_unfolded" => {
                steps(1)?;
                ensure(
                    self.studio_shown("Desdobrar: 10 ilhas viraram 3, no mesmo tamanho."),
                    "A nota do canto deveria dizer as ilhas e o tamanho",
                )?;
                ensure(
                    self.editor.console.messages.iter().any(|line| {
                        line == "Desdobrar em Cano: 10 ilhas viraram 3, a 60 pixels por unidade \
                                 da peça (antes, 60)."
                    }),
                    "O Console deveria ter os números do Desdobrar",
                )?;
                ensure(
                    uv.overlapping == 0 && self.studio_pixels()? != self.paint_images()?.0,
                    "A pintura deveria ir junto, sem faces umas sobre as outras",
                )?;
                self.uv_pipe(3)
            }
            "est_uv_folded_again" => {
                steps(0)?;
                let (before, now) = self.paint_images()?;
                ensure(before == now, "Ctrl+Z deveria devolver os pixels")?;
                let faces = self.studio_mesh()?.data().faces.iter();
                for face in faces.map(|face| face.id) {
                    ensure(
                        self.uv_corners(face)? == self.uv_corners_before(face)?,
                        "Ctrl+Z deveria devolver os UVs no mesmo passo",
                    )?;
                }
                self.uv_pipe(10)
            }
            "est_uv_unfold_narrow" => {
                steps(0)?;
                for control in ["Auto UV", "Desdobrar", "Dobra até", "Projetar da vista"] {
                    ensure(
                        self.editor.qa_icon_rect(control).is_some(),
                        &format!("O menu Opções deveria ter: {control}"),
                    )?;
                }
                ensure(
                    self.studio_shown("45°")
                        && self.editor.qa_icon_rect("Opções do desdobrar").is_none(),
                    "Em Opções o Desdobrar tem o campo do ângulo, sem a seta",
                )
            }
            _ => Err(format!("Check desconhecido: {label}")),
        }
    }
    /// The Studio's choice of display is `mode` with the edges box as `edges`, and the renderer
    /// kept none of it after drawing the frame.
    fn studio_display(&self, mode: DisplayMode, edges: bool) -> Result<(), String> {
        let view = &self.editor.view;
        ensure(
            view.studio_display == mode && view.studio_edges == edges,
            &format!(
                "Exibição {:?} com arestas {}, esperada {mode:?} com arestas {edges}",
                view.studio_display, view.studio_edges
            ),
        )?;
        ensure(
            self.editor.renderer.display == oxy_render::Display::default(),
            "A exibição vale só em volta do desenho do Estúdio",
        )
    }
    /// The picture of the front view is at `opacity` per cent and marked to show or not, and
    /// the renderer kept none of it after drawing the frame.
    fn studio_reference(&self, opacity: u8, visible: bool) -> Result<(), String> {
        let (_, found, shown) = self
            .editor
            .qa_reference(CameraView::Front)
            .ok_or("A vista Frente deveria ter a imagem de referência")?;
        ensure(
            found == opacity && shown == visible,
            &format!("Imagem a {found}% e Mostrar {shown}, esperados {opacity}% e {visible}"),
        )?;
        ensure(
            self.editor.renderer.reference.is_none(),
            "A imagem vale só em volta do desenho do Estúdio",
        )
    }
    /// A file of the fixture, beside the project.
    fn studio_file(&self, name: &str) -> Result<PathBuf, String> {
        let project = self.editor.path.as_ref().ok_or("Projeto sem pasta")?;
        Ok(project.parent().ok_or("Projeto sem pasta")?.join(name))
    }
    /// The pixels of the viewport in the capture `name`, as red, green and blue.
    fn studio_viewport_pixels(&self, name: &str) -> Result<Vec<[u8; 3]>, String> {
        let image = image::open(self.output.join(name))
            .map_err(|error| error.to_string())?
            .to_rgba8();
        let viewport = self.surface.native_viewport.ok_or("Viewport ausente")?;
        let viewport = Rect::from_min_max(
            (viewport.min.to_vec2() * self.surface.pixels_per_point).to_pos2(),
            (viewport.max.to_vec2() * self.surface.pixels_per_point).to_pos2(),
        );
        Ok(image
            .enumerate_pixels()
            .filter(|(x, y, _)| viewport.contains(Pos2::new(*x as f32, *y as f32)))
            .map(|(_, _, pixel)| [pixel.0[0], pixel.0[1], pixel.0[2]])
            .collect())
    }
    /// What the viewport of the capture `name` shows of each way of drawing the pieces.
    fn studio_display_pixels(&self, name: &str) -> Result<DisplayPixels, String> {
        let mut seen = DisplayPixels::default();
        for [r, g, b] in self.studio_viewport_pixels(name)? {
            if g > r.saturating_add(40) && g > b.saturating_add(40) {
                seen.painted += 1;
            } else if near([r, g, b], &crate::theme::STUDIO_WIRE.to_array(), 2) {
                seen.wire += 1;
            } else if near([r, g, b], &crate::theme::STUDIO_EDGE.to_array(), 2) {
                seen.edge += 1;
            } else if r.abs_diff(g) <= 8 && g.abs_diff(b) <= 8 && (76..=215).contains(&r) {
                seen.grey += 1;
            }
        }
        Ok(seen)
    }
    /// The viewport of the capture `name` shows the reference picture over the neutral stage at
    /// `percent` per cent, around the piece, or does not show it at any strength.
    fn studio_reference_pixels(&self, name: &str, percent: Option<u8>) -> Result<(), String> {
        let stage = crate::theme::STUDIO_STAGE.to_array();
        let blended = |percent: u8| -> [u8; 3] {
            std::array::from_fn(|channel| {
                let (behind, picture) = (f32::from(stage[channel]), f32::from(REFERENCE[channel]));
                (behind + (picture - behind) * f32::from(percent) / 100.).round() as u8
            })
        };
        let pixels = self.studio_viewport_pixels(name)?;
        let count = |percent: u8| {
            let color = blended(percent);
            pixels
                .iter()
                .filter(|pixel| near(**pixel, &color, 3))
                .count()
        };
        match percent {
            Some(percent) => ensure(
                count(percent) > FILLED,
                &format!(
                    "A imagem a {percent}% deveria aparecer em volta da peça em {name}: {} pixels",
                    count(percent)
                ),
            ),
            None => ensure(
                [30, 60, 100]
                    .into_iter()
                    .all(|percent| count(percent) < FEW),
                &format!("Nenhuma imagem de referência deveria aparecer em {name}"),
            ),
        }
    }
    /// Pixels of a capture in the color of the neutral stage, in the color of its grid inside
    /// the viewport (the text of the panels is that color at its edges) and all of them. A
    /// little margin for egui's dithering.
    fn studio_stage_pixels(&self, name: &str) -> Result<(usize, usize, usize), String> {
        let image = image::open(self.output.join(name))
            .map_err(|error| error.to_string())?
            .to_rgba8();
        let viewport = self.surface.native_viewport.ok_or("Viewport ausente")?;
        let viewport = Rect::from_min_max(
            (viewport.min.to_vec2() * self.surface.pixels_per_point).to_pos2(),
            (viewport.max.to_vec2() * self.surface.pixels_per_point).to_pos2(),
        );
        let matches = |pixel: &image::Rgba<u8>, color: Color32| {
            let color = color.to_array();
            (0..3).all(|c| pixel.0[c].abs_diff(color[c]) <= 2)
        };
        let stage = image
            .pixels()
            .filter(|pixel| matches(pixel, crate::theme::STUDIO_STAGE))
            .count();
        let grid = image
            .enumerate_pixels()
            .filter(|(x, y, pixel)| {
                viewport.contains(Pos2::new(*x as f32, *y as f32))
                    && matches(pixel, crate::theme::STUDIO_GRID)
            })
            .count();
        Ok((stage, grid, image.pixels().len()))
    }
    /// The camera is in `view` with this projection, and the status line says so.
    fn studio_view(
        &self,
        view: Option<CameraView>,
        orthographic: bool,
        hint: &str,
    ) -> Result<(), String> {
        let camera = &self.editor.camera;
        ensure(
            camera.current_view() == view,
            &format!("Vista {:?}, esperada {view:?}", camera.current_view()),
        )?;
        ensure(
            camera.orthographic == orthographic,
            &format!("Projeção ortográfica: {}", camera.orthographic),
        )?;
        ensure(
            self.surface.texts.iter().any(|t| t.text == hint),
            &format!("O status deveria dizer: {hint}"),
        )
    }
}
fn ensure(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}
fn studio_time(qa: &NativeQa, expected: f32) -> Result<(), String> {
    let time = qa.editor.studio.animation.time;
    ensure(
        (time - expected).abs() < 1e-4,
        &format!("Cursor em {time}, esperado {expected}"),
    )
}

#[test]
#[ignore = "Native WGPU window: vertex move, diagonal swap, eraser, stroke strength, collider and timeline keys"]
#[cfg(target_os = "windows")]
fn native_estudio_unlocked_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("estudio/pacote-1");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-estudio-1-{}", new_id()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Estúdio destravado", SceneKind::ThreeD).unwrap();
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Atlas".into(),
        kind: AssetKind::Texture,
        path: "assets/atlas.png".into(),
        model: None,
    });
    PaintImage::new(256, 256, TEXTURE_BASE)
        .unwrap()
        .save(&root.join("assets/atlas.png"))
        .unwrap();
    let mut piece = Entity::new("Peça", None);
    piece.mesh =
        Some(geometry::primitives::generate(Primitive::Cube, 8, Default::default()).unwrap());
    piece.material.texture = Some(texture);
    piece.collider = Some(Collider::default());
    let mut clip = Clip::new("Andar");
    clip.duration = 1.;
    piece.clips.push(clip);
    project.scenes[0].entities.push(piece);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA Estúdio destravado",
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
            qa.actions = VecDeque::from([
                Action::SelectEntity("Peça"),
                Action::Click("Estúdio"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                Action::Check("est_no_collider"),
                Action::Screenshot("no-collider.png"),
                Action::Key(Key::C, false),
                Action::Wait(3),
                Action::Check("est_collider_tool"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Key(Key::Num4, false),
                Action::Wait(2),
                Action::ComponentClick([0.5, 0.5, 0.5], false),
                Action::Wait(2),
                Action::Check("est_vertex_selected"),
                Action::GizmoDelta(70.),
                Action::Wait(3),
                Action::Check("est_vertex_moved"),
                Action::Screenshot("vertex-fold.png"),
                // The vertex went along X: of the faces around it, only the +X one left its plane.
                Action::Key(Key::Num2, false),
                Action::Wait(2),
                Action::ComponentClick([0.5, -0.2, -0.2], false),
                Action::Wait(3),
                Action::Check("est_fold_selected"),
                Action::Check("est_mesh_card"),
                Action::Screenshot("fold-selected.png"),
                Action::Chord(Key::D, Modifiers::SHIFT),
                Action::Wait(3),
                Action::Check("est_diagonal_swapped"),
                Action::Screenshot("fold-swapped.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_diagonal_undone"),
                // The card's button and the Malha menu do what the key does.
                Action::Click("Trocar diagonal"),
                Action::Wait(3),
                Action::Check("est_diagonal_swapped"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_diagonal_undone"),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::ClickLeftmost("Trocar diagonal"),
                Action::Wait(3),
                Action::Check("est_diagonal_swapped"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_diagonal_undone"),
                Action::Key(Key::Num1, false),
                Action::Wait(3),
                Action::Check("est_no_fold_line"),
                Action::Click("Pintura"),
                Action::Wait(3),
                Action::Check("est_paint_colour"),
                Action::Wait(2),
                Action::Paint,
                Action::Wait(4),
                Action::Check("est_translucent_once"),
                Action::Screenshot("translucent-stroke.png"),
                Action::Click("Borracha"),
                Action::Wait(2),
                Action::Paint,
                Action::Wait(4),
                Action::Check("est_eraser_cleared"),
                Action::Screenshot("eraser.png"),
                // Ctrl+Z brings the whole coat back, so the next stroke has pixels to erase.
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_translucent_once"),
                Action::Click("Pincel"),
                Action::Wait(2),
                Action::Click("Cor do pincel"),
                Action::Wait(2),
                Action::Check("est_palette_note"),
                Action::Click("Transparente"),
                Action::Click("Cor do pincel"),
                Action::Wait(2),
                Action::Paint,
                Action::Wait(4),
                Action::Check("est_erased"),
                Action::Screenshot("erased.png"),
                Action::Click("Animação"),
                Action::Wait(3),
                Action::Check("est_time_start"),
                Action::Key(Key::Space, false),
                Action::Wait(1),
                Action::Check("est_playing"),
                Action::Key(Key::Space, false),
                Action::Wait(1),
                Action::Check("est_paused"),
                Action::Key(Key::ArrowRight, false),
                Action::Wait(1),
                Action::Check("est_one_frame"),
                Action::Chord(Key::ArrowRight, Modifiers::SHIFT),
                Action::Wait(1),
                Action::Check("est_ten_frames"),
                Action::Key(Key::End, false),
                Action::Wait(1),
                Action::Check("est_end"),
                Action::Key(Key::Home, false),
                Action::Wait(1),
                Action::Check("est_start"),
                Action::Screenshot("timeline-keys.png"),
                // Views: the neutral stage, the keys, the disc and the menu.
                Action::Click("Modelagem"),
                Action::Wait(3),
                Action::Check("est_neutral_default"),
                Action::Screenshot("neutral-stage.png"),
                Action::Check("est_neutral_pixels"),
                Action::Click("Visualização"),
                Action::Wait(2),
                Action::Click("Mostrar grade"),
                Action::Wait(3),
                Action::Screenshot("neutral-grid.png"),
                Action::Check("est_grid_pixels"),
                Action::Click("Visualização"),
                Action::Wait(2),
                Action::Click("Mostrar grade"),
                Action::Wait(3),
                Action::Chord(Key::Num1, Modifiers::ALT),
                Action::Wait(3),
                Action::Check("est_alt_front"),
                Action::Screenshot("view-front.png"),
                Action::Chord(Key::Num5, Modifiers::ALT),
                Action::Wait(3),
                Action::Check("est_alt_top"),
                Action::Screenshot("view-top.png"),
                Action::Chord(Key::Num0, Modifiers::ALT),
                Action::Wait(3),
                Action::Check("est_alt_zero"),
                Action::Click("Vista da direita"),
                Action::Wait(3),
                Action::Check("est_disc_right"),
                // A drag on the disc turns the camera; a click on an end goes back to its view.
                Action::DragHold("Vista da direita", "Vista do topo"),
                Action::Wait(2),
                Action::Release,
                Action::Wait(3),
                Action::Check("est_disc_dragged"),
                Action::Click("Vista da direita"),
                Action::Wait(3),
                Action::Check("est_disc_right"),
                Action::Click("Visualização"),
                Action::Wait(2),
                Action::Screenshot("view-menu.png"),
                Action::Click("Perspectiva"),
                Action::Wait(3),
                Action::Check("est_menu_perspective"),
                Action::Click("Visualização"),
                Action::Wait(2),
                Action::Click("Ortográfica"),
                Action::Wait(3),
                Action::Check("est_menu_orthographic"),
                Action::Click("Visualização"),
                Action::Wait(2),
                Action::Click("Base"),
                Action::Wait(3),
                Action::Check("est_menu_base"),
                Action::Click("Visualização"),
                Action::Wait(2),
                Action::Click("Céu da cena"),
                Action::Wait(3),
                Action::Check("est_backdrop_scene"),
                Action::Screenshot("scene-backdrop.png"),
                Action::Check("est_backdrop_scene_pixels"),
                Action::Click("Visualização"),
                Action::Wait(2),
                Action::Click("Neutro"),
                Action::Wait(3),
                Action::Check("est_backdrop_neutral"),
                Action::Check("est_grid_hidden"),
                Action::GizmoHold(60.),
                Action::Wait(3),
                Action::Check("est_grid_moving"),
                Action::Screenshot("grid-moving.png"),
                Action::Release,
                Action::Wait(3),
                Action::Check("est_grid_hidden"),
            ]);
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
    std::fs::write(output.join("native-estudio-1.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}

#[test]
#[ignore = "Native WGPU window: loop, ring and connected selection, weld, dissolve, face copies, mirror and thickness"]
#[cfg(target_os = "windows")]
fn native_estudio_modeling_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("estudio/pacote-2");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-estudio-2-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Estúdio: malha", SceneKind::ThreeD).unwrap();
    // A cube cut once around, across its edges along X: the cut is a loop of four edges, where
    // the corners of a plain cube would stop every loop at one edge.
    let cube = geometry::primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
    let along_x = cube
        .data()
        .edges
        .iter()
        .find(|edge| {
            let [a, b] = edge.vertices.map(|v| cube.position(v).unwrap());
            (a.x - b.x).abs() > 0.5
        })
        .unwrap()
        .id;
    let mut piece = Entity::new("Peça", None);
    piece.mesh = Some(
        geometry::cuts::loop_cut(&cube, along_x, 1, 0.)
            .unwrap()
            .output
            .mesh,
    );
    project.scenes[0].entities.push(piece);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA Estúdio: malha",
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
            // Ctrl as Windows reports it.
            let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
            qa.actions = VecDeque::from([
                Action::SelectEntity("Peça"),
                Action::Click("Estúdio"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                // The loop, the ring and what Shift adds, in the scene and from the Malha menu.
                Action::Key(Key::Num3, false),
                Action::Wait(2),
                Action::ComponentGesture(TOP_CUT, Modifiers::ALT, false),
                Action::Wait(3),
                Action::Check("est_loop"),
                Action::Screenshot("edge-loop.png"),
                Action::ComponentGesture(TOP_CUT, ctrl | Modifiers::ALT, false),
                Action::Wait(3),
                Action::Check("est_ring"),
                Action::ComponentGesture(
                    [0.25, 0.5, 0.5],
                    Modifiers::ALT | Modifiers::SHIFT,
                    false,
                ),
                Action::Wait(3),
                Action::Check("est_ring_plus"),
                // Another mode and back empties the selection: no handle is left in the way
                // of the next plain click.
                Action::Key(Key::Num4, false),
                Action::Key(Key::Num3, false),
                Action::Wait(2),
                Action::ComponentClick(TOP_CUT, false),
                Action::Wait(2),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Check("est_menu"),
                Action::Screenshot("malha-menu.png"),
                Action::Click("Selecionar loop"),
                Action::Wait(3),
                Action::Check("est_loop"),
                Action::Key(Key::Num4, false),
                Action::Key(Key::Num3, false),
                Action::Wait(2),
                Action::ComponentClick(TOP_CUT, false),
                Action::Wait(2),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Selecionar anel"),
                Action::Wait(3),
                Action::Check("est_ring"),
                // An entry that does not fit the mode is off, says why and does nothing.
                Action::Check("est_mark"),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Check("est_hover_duplicate"),
                Action::WaitSeconds(1.),
                Action::Check("est_disabled_reason"),
                Action::Screenshot("menu-disabled.png"),
                Action::Click("Duplicar faces"),
                Action::Wait(3),
                Action::Check("est_menu_refused"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                // Ctrl+D with edges selected duplicates nothing, the piece included, and the
                // status line says where it works.
                Action::Key(Key::D, true),
                Action::Wait(3),
                Action::Check("est_duplicate_hint"),
                // Duplicar faces: the copy comes selected with Mover, even from Girar. Then a
                // double click and Ctrl+L take the cube without the copy.
                Action::Key(Key::Num2, false),
                Action::Wait(2),
                Action::Key(Key::E, false),
                Action::Wait(2),
                Action::ComponentClick(SIDE_FACE, false),
                Action::Wait(3),
                Action::Check("est_mark"),
                Action::Key(Key::D, true),
                Action::Wait(3),
                Action::Check("est_duplicated"),
                Action::Screenshot("faces-duplicated.png"),
                Action::GizmoDelta(70.),
                Action::Wait(3),
                Action::Check("est_copy_moved"),
                Action::ComponentGesture(TOP_FACE, Modifiers::NONE, true),
                Action::Wait(3),
                Action::Check("est_connected"),
                Action::Screenshot("connected.png"),
                Action::ComponentClick(TOP_FACE, false),
                Action::Wait(2),
                Action::Key(Key::L, true),
                Action::Wait(3),
                Action::Check("est_connected"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_base"),
                Action::ComponentClick(SIDE_FACE, false),
                Action::Wait(3),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Duplicar faces"),
                Action::Wait(3),
                Action::Check("est_duplicated"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_base"),
                // Mesclar: in the centre by the key and by the menu, then by distance.
                Action::Key(Key::Num4, false),
                Action::Wait(2),
                Action::ComponentClick(CORNER, false),
                Action::ComponentClick(CUT_END, true),
                Action::Wait(3),
                Action::Check("est_mark"),
                Action::Chord(Key::M, Modifiers::SHIFT),
                Action::Wait(3),
                Action::Check("est_merged"),
                Action::Screenshot("merged.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_base"),
                Action::ComponentClick(CORNER, false),
                Action::ComponentClick(CUT_END, true),
                Action::Wait(3),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Mesclar vértices"),
                Action::Wait(3),
                Action::Check("est_merge_menu"),
                Action::Screenshot("merge-menu.png"),
                Action::Click("No centro"),
                Action::Wait(3),
                Action::Check("est_merged"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_base"),
                Action::ComponentClick(CORNER, false),
                Action::ComponentClick(CUT_END, true),
                Action::Wait(3),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Mesclar vértices"),
                Action::Wait(3),
                Action::Click("Por distância…"),
                Action::Wait(4),
                Action::Check("est_distance_card"),
                Action::Screenshot("merge-distance.png"),
                // Half a metre apart: at 0,6 m the two meet, and Enter applies the card.
                Action::EditValue("Distância", "0.6"),
                Action::Wait(4),
                Action::Check("est_distance_applied"),
                Action::Screenshot("merge-distance-applied.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_base"),
                // Dissolver: the whole cut comes out and the cube is as before it.
                Action::Key(Key::Num3, false),
                Action::Wait(2),
                Action::ComponentGesture(TOP_CUT, Modifiers::ALT, false),
                Action::Wait(3),
                Action::Check("est_loop"),
                Action::Check("est_mark"),
                Action::Chord(Key::Delete, ctrl),
                Action::Wait(3),
                Action::Check("est_dissolved"),
                Action::Screenshot("dissolved.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_base"),
                Action::ComponentGesture(TOP_CUT, Modifiers::ALT, false),
                Action::Wait(3),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Dissolver"),
                Action::Wait(3),
                Action::Check("est_dissolved"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_base"),
                // Espelhar geometria, in Object mode. The cube is centred on its pivot, across
                // the mirror, so the card opens with the weld off. Turned on, the weld is
                // refused: the card says why and stays, Enter included, until the weld goes.
                Action::Key(Key::Num1, false),
                Action::Wait(3),
                Action::Check("est_mark"),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Espelhar geometria…"),
                Action::Wait(4),
                Action::Check("est_mirror_preview"),
                Action::ClickControl("Soldar no plano"),
                Action::Wait(3),
                Action::Check("est_mirror_refused"),
                Action::Screenshot("mirror-refused.png"),
                Action::Key(Key::Enter, false),
                Action::Wait(3),
                Action::Check("est_mirror_refused"),
                Action::ClickControl("Soldar no plano"),
                Action::Wait(3),
                Action::Check("est_mirror_preview"),
                Action::ClickControl("Z"),
                Action::Wait(3),
                Action::Check("est_mirror_preview"),
                Action::Screenshot("mirror-card.png"),
                Action::Click("Aplicar"),
                Action::Wait(4),
                Action::Check("est_mirror_applied"),
                Action::Screenshot("mirror-applied.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_base"),
                // Cancelar leaves the piece and the undo as they were.
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Espelhar geometria…"),
                Action::Wait(4),
                Action::Check("est_mirror_preview"),
                Action::Click("Cancelar"),
                Action::Wait(3),
                Action::Check("est_base"),
                // Dar espessura: without a face of its top the cube is an open surface.
                Action::Key(Key::Num2, false),
                Action::Wait(2),
                Action::ComponentClick([0.25, 0.5, 0.], false),
                Action::Wait(2),
                Action::Key(Key::Delete, false),
                Action::Wait(3),
                Action::Check("est_open"),
                Action::Key(Key::Num1, false),
                Action::Wait(3),
                Action::Check("est_mark"),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Dar espessura…"),
                Action::Wait(4),
                Action::Check("est_thick_preview"),
                Action::Screenshot("thickness-card.png"),
                Action::EditValue("Espessura", "0.1"),
                Action::Wait(4),
                Action::Check("est_thick_applied"),
                Action::Screenshot("thickness-applied.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_thick_undone"),
            ]);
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
    std::fs::write(output.join("native-estudio-2.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}

/// What the options row of Gradiente shows, when all of it fits.
const GRADIENT_OPTIONS: [&str; 6] = [
    "Segunda cor",
    "Transparente",
    "Faixas",
    "Onde: face",
    "Opacidade",
    "Só nas faces selecionadas",
];

/// Two pixels of a 256 pixel image on the island of `face`, a quarter and three quarters of the
/// way across it.
fn gradient_ends(face: &geometry::Face) -> [[i64; 2]; 2] {
    let corners = || {
        face.corners
            .iter()
            .map(|corner| glam::Vec2::from(corner.uv))
    };
    let low = corners().reduce(glam::Vec2::min).unwrap();
    let high = corners().reduce(glam::Vec2::max).unwrap();
    [0.25, 0.75].map(|across| {
        let at = (low + (high - low) * glam::Vec2::new(across, 0.5)) * 256.;
        [at.x as i64, at.y as i64]
    })
}

#[test]
#[ignore = "Native WGPU window: brush options, two colours and palette, line, fill modes, face lock, texture zoom and size"]
#[cfg(target_os = "windows")]
fn native_estudio_painting_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("estudio/pacote-3");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-estudio-3-{}", new_id()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Estúdio: pintura", SceneKind::ThreeD).unwrap();
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Atlas".into(),
        kind: AssetKind::Texture,
        path: "assets/atlas.png".into(),
        model: None,
    });
    PaintImage::new(256, 256, TEXTURE_BASE)
        .unwrap()
        .save(&root.join("assets/atlas.png"))
        .unwrap();
    let cube = geometry::primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
    // The face whose island is nearest the middle of the image, which the stroke of the flow
    // crosses, and the one farthest from it.
    let from_middle = |face: &geometry::Face| {
        let middle = face
            .corners
            .iter()
            .map(|corner| glam::Vec2::from(corner.uv))
            .sum::<glam::Vec2>()
            / face.corners.len() as f32;
        middle.distance(glam::Vec2::splat(0.48))
    };
    let by_distance =
        |a: &&geometry::Face, b: &&geometry::Face| from_middle(a).total_cmp(&from_middle(b));
    let near = cube.data().faces.iter().min_by(by_distance).unwrap().id;
    let far = cube.data().faces.iter().max_by(by_distance).unwrap().id;
    // The middles of the pixels the gradient starts and ends at.
    let [gradient_from, gradient_to] = gradient_ends(cube.face(near).unwrap())
        .map(|end| end.map(|pixel| (pixel as f32 + 0.5) / 256.));
    let mut piece = Entity::new("Peça", None);
    piece.mesh = Some(cube);
    piece.material.texture = Some(texture);
    project.scenes[0].entities.push(piece);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA Estúdio: pintura",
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
            // The middles of two pixels of the image, 64 by 40 pixels from corner to corner.
            let [shape_from, shape_to] = [[40., 40.], [103., 79.]]
                .map(|[x, y]: [f32; 2]| [(x + 0.5) / 256., (y + 0.5) / 256.]);
            // A stroke that starts and ends outside the rectangle between them.
            let [across_from, across_to] = [[30., 30.], [115., 90.]]
                .map(|[x, y]: [f32; 2]| [(x + 0.5) / 256., (y + 0.5) / 256.]);
            // Thirty pixels right and twenty down, from inside that rectangle.
            let [piece_from, piece_to] = [[70., 60.], [100., 80.]]
                .map(|[x, y]: [f32; 2]| [(x + 0.5) / 256., (y + 0.5) / 256.]);
            // Where the pasted piece is held, and where it goes: over the straight line.
            let [pasted_from, pasted_to] = [[100., 80.], [100., 184.]]
                .map(|[x, y]: [f32; 2]| [(x + 0.5) / 256., (y + 0.5) / 256.]);
            let stamp = |x: f32, y: f32| [(x + 0.5) / 256., (y + 0.5) / 256.];
            // Preencher by face fills the far face; the lock holds painting to the near one.
            qa.paint_faces = Some((far, near));
            qa.actions = VecDeque::from([
                Action::SelectEntity("Peça"),
                Action::Click("Estúdio"),
                Action::Click("Pintura"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                Action::Check("est_paint_start"),
                Action::Screenshot("pintura.png"),
                // The two colours and the palette of the project.
                Action::Click("Cor do pincel"),
                Action::Wait(3),
                Action::Check("est_colors_popup"),
                Action::Screenshot("pintura-cores-vazia.png"),
                Action::Check("est_paint_mark"),
                Action::Click("+ Cor atual"),
                Action::Wait(3),
                Action::Check("est_palette_added"),
                Action::ClickControl("Trocar"),
                Action::Wait(2),
                Action::Check("est_swapped"),
                Action::Click("+ Cor atual"),
                Action::Wait(3),
                Action::Check("est_palette_two"),
                Action::ClickControl("Transparente"),
                Action::Wait(2),
                Action::Check("est_transparent_picked"),
                Action::ClickControl("#E9E4D4"),
                Action::Wait(2),
                Action::Check("est_swapped"),
                Action::ClickControl("Trocar"),
                Action::Wait(2),
                Action::Check("est_colors_back"),
                Action::Screenshot("pintura-cores.png"),
                Action::Click("Cor do pincel"),
                Action::Wait(2),
                // The options of the brush, and a stroke of one coat at half strength.
                Action::EditValue("Raio", "4"),
                Action::Wait(2),
                Action::EditValue("Opacidade", "50"),
                Action::Wait(2),
                Action::Click("Quadrado"),
                Action::Wait(3),
                Action::Check("est_brush_options"),
                Action::Screenshot("pintura-opcoes.png"),
                Action::Check("est_paint_mark"),
                Action::Paint,
                Action::Wait(4),
                Action::Check("est_stroke"),
                // A click and a Shift+click: a straight line between the two.
                Action::Click("Redondo"),
                Action::EditValue("Opacidade", "100"),
                Action::Wait(2),
                Action::EditValue("Raio", "2"),
                Action::Wait(2),
                Action::Check("est_paint_mark"),
                Action::ImageClick([0.2, 0.8], Modifiers::NONE),
                Action::Wait(4),
                Action::ImageClick([0.8, 0.8], Modifiers::SHIFT),
                Action::Wait(4),
                Action::Check("est_line"),
                Action::Screenshot("pintura-linha.png"),
                // X swaps the colours, and Alt+click brings the colour of the line back.
                Action::Key(Key::X, false),
                Action::Wait(2),
                Action::Check("est_swapped"),
                Action::Check("est_paint_mark"),
                Action::ImageClick([0.5, 0.8], Modifiers::ALT),
                Action::Wait(4),
                Action::Check("est_alt_picked"),
                // The zoom of the texture: the wheel, Ajustar, the + button and a click at 200%.
                Action::ScrollAt("Imagem da textura", 200.),
                Action::WaitSeconds(0.6),
                Action::Check("est_zoomed"),
                Action::Screenshot("pintura-zoom.png"),
                Action::Click("Ajustar"),
                Action::Wait(3),
                Action::Check("est_fitted"),
                Action::ClickControl("Aumentar o zoom"),
                Action::Wait(3),
                Action::Check("est_zoom_200"),
                Action::Check("est_paint_mark"),
                Action::CanvasClick([0.5, 0.25]),
                Action::Wait(4),
                Action::Check("est_zoom_dot"),
                Action::Screenshot("pintura-zoom-200.png"),
                Action::Click("Ajustar"),
                Action::Wait(3),
                Action::Check("est_fitted"),
                // The keys of the tools and of the radius.
                Action::Key(Key::E, false),
                Action::Wait(2),
                Action::Check("est_tool_eraser"),
                Action::Key(Key::G, false),
                Action::Wait(2),
                Action::Check("est_tool_fill"),
                Action::Key(Key::I, false),
                Action::Wait(2),
                Action::Check("est_tool_sample"),
                Action::Key(Key::F, false),
                Action::Wait(2),
                Action::Check("est_tool_select"),
                Action::Key(Key::B, false),
                Action::Wait(2),
                Action::Check("est_tool_brush"),
                Action::Key(Key::CloseBracket, false),
                Action::Wait(2),
                Action::Check("est_radius_up"),
                Action::Key(Key::OpenBracket, false),
                Action::Wait(2),
                Action::Check("est_radius_down"),
                // Formas: the outline of an ellipse, given up with Esc while the button is
                // held, and a circle with Shift, undone with Ctrl+Z.
                Action::Key(Key::U, false),
                Action::Wait(3),
                Action::Check("est_tool_shapes"),
                Action::Screenshot("pintura-formas.png"),
                Action::Click("Elipse"),
                Action::Wait(2),
                Action::Click("Contorno"),
                Action::Wait(2),
                Action::Check("est_paint_mark"),
                Action::ImageHold(shape_from, shape_to, Modifiers::NONE),
                Action::Wait(3),
                Action::Check("est_shape_held"),
                Action::Screenshot("pintura-formas-arraste.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(2),
                Action::Check("est_shape_none"),
                Action::Release,
                Action::Wait(2),
                Action::Check("est_shape_none"),
                Action::ImageHold(shape_from, shape_to, Modifiers::SHIFT),
                Action::Wait(3),
                Action::Release,
                Action::Wait(3),
                Action::Check("est_shape_circle"),
                Action::Screenshot("pintura-formas-circulo.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_shape_none"),
                // Gradiente inside one face: smooth, then in bands, each undone with Ctrl+Z.
                Action::Key(Key::D, false),
                Action::Wait(3),
                Action::Check("est_tool_gradient"),
                // Since the Alt+click on the line both colours are red: one on the bare texture
                // and X leave the gradient two to go between.
                Action::ImageClick([0.5, 0.9], Modifiers::ALT),
                Action::Wait(4),
                Action::Key(Key::X, false),
                Action::Wait(2),
                Action::Check("est_gradient_colors"),
                Action::Screenshot("pintura-gradiente.png"),
                Action::Check("est_paint_mark"),
                Action::ImageHold(gradient_from, gradient_to, Modifiers::NONE),
                Action::Wait(3),
                Action::Check("est_gradient_held"),
                Action::Screenshot("pintura-gradiente-arraste.png"),
                Action::Release,
                Action::Wait(3),
                Action::Check("est_gradient_face"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_shape_none"),
                Action::ClickControl("Faixas"),
                Action::Wait(2),
                Action::ImageHold(gradient_from, gradient_to, Modifiers::NONE),
                Action::Wait(3),
                Action::Release,
                Action::Wait(3),
                Action::Check("est_gradient_bands"),
                Action::Screenshot("pintura-gradiente-faixas.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_shape_none"),
                // Selecionar área: a rectangle, the piece darker past it, the brush across its border, Delete with the
                // piece still there, and Esc. The ants ask for few frames.
                Action::Key(Key::M, false),
                Action::Wait(3),
                Action::Check("est_tool_area"),
                Action::Screenshot("pintura-area-antes.png"),
                Action::ImageHold(shape_from, shape_to, Modifiers::NONE),
                Action::Wait(3),
                Action::Check("est_area_held"),
                Action::Screenshot("pintura-area-arraste.png"),
                Action::Release,
                Action::Wait(3),
                Action::Check("est_area_marked"),
                Action::Screenshot("pintura-area-marcada.png"),
                Action::Check("est_area_on_piece"),
                Action::Idle,
                Action::Key(Key::B, false),
                Action::Wait(2),
                Action::ImageDrag(across_from, across_to),
                Action::Wait(3),
                Action::Check("est_area_stroke"),
                Action::Screenshot("pintura-area-pincel.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_area_marked"),
                Action::Key(Key::Delete, false),
                Action::Wait(3),
                Action::Check("est_area_erased"),
                Action::Screenshot("pintura-area-apagada.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_area_marked"),
                // Its pixels lifted by a drag, the arrows, a turn, Enter and Ctrl+Z; then lifted again and given up.
                Action::Key(Key::M, false),
                Action::Wait(3),
                Action::Check("est_area_marked"),
                Action::ImageHold(piece_from, piece_to, Modifiers::NONE),
                Action::Wait(3),
                Action::Check("est_piece_dragged"),
                Action::Screenshot("pintura-pedaco-arraste.png"),
                Action::Release,
                Action::Wait(3),
                Action::Check("est_piece_dragged"),
                Action::Screenshot("pintura-pedaco.png"),
                Action::Idle,
                Action::Key(Key::ArrowRight, false),
                Action::Chord(Key::ArrowDown, Modifiers::SHIFT),
                Action::Wait(3),
                Action::Check("est_piece_arrows"),
                Action::Key(Key::R, false),
                Action::Wait(3),
                Action::Check("est_piece_turned"),
                Action::Screenshot("pintura-pedaco-girado.png"),
                Action::Key(Key::Enter, false),
                Action::Wait(3),
                Action::Check("est_piece_landed"),
                Action::Screenshot("pintura-pedaco-pousado.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_piece_none"),
                Action::Key(Key::ArrowLeft, false),
                Action::Wait(3),
                Action::Check("est_piece_again"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Check("est_piece_none"),
                // Copied, pasted, dragged and landed; cut, and pasted again by the button.
                Action::Clipboard {
                    clip: ClipKey::Copy,
                    shift: false,
                },
                Action::Wait(3),
                Action::Check("est_piece_none"),
                Action::Clipboard {
                    clip: ClipKey::Paste,
                    shift: false,
                },
                Action::Wait(3),
                Action::Check("est_clip_pasted"),
                Action::ImageDrag(pasted_from, pasted_to),
                Action::Wait(3),
                Action::Check("est_clip_dragged"),
                Action::Screenshot("pintura-colado.png"),
                Action::Key(Key::Enter, false),
                Action::Wait(3),
                Action::Check("est_clip_landed"),
                Action::Screenshot("pintura-colado-pousado.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_clip_undone"),
                Action::Clipboard {
                    clip: ClipKey::Cut,
                    shift: false,
                },
                Action::Wait(3),
                Action::Check("est_clip_cut"),
                Action::Screenshot("pintura-cortado.png"),
                Action::ClickControl("Colar"),
                Action::Wait(3),
                Action::Check("est_clip_button"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Check("est_clip_cut"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_clip_undone"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Check("est_area_gone"),
                Action::Key(Key::B, false),
                Action::Wait(2),
                Action::Check("est_tool_brush"),
                // Carimbo: nothing without an origin; the red line copied in each mode, and on
                // the piece, with the marker and the dashes of where it reads.
                Action::Check("est_paint_mark"),
                Action::Key(Key::S, false),
                Action::Wait(3),
                Action::ImageDrag(stamp(100., 60.), stamp(140., 60.)),
                Action::Wait(3),
                Action::Check("est_stamp_none"),
                Action::Screenshot("pintura-carimbo-sem-origem.png"),
                Action::EditValue("Raio", "4"),
                Action::Wait(2),
                Action::PieceClick(Modifiers::CTRL),
                Action::Wait(3),
                Action::Check("est_stamp_on_piece"),
                Action::ImageClick(stamp(100., 204.), Modifiers::CTRL),
                Action::Wait(3),
                Action::Check("est_stamp_marked"),
                Action::ImageHold(stamp(100., 60.), stamp(140., 60.), Modifiers::NONE),
                Action::Wait(3),
                Action::Check("est_stamp_held"),
                Action::Screenshot("pintura-carimbo-arraste.png"),
                Action::Release,
                Action::Wait(3),
                Action::Check("est_stamp_first"),
                Action::Screenshot("pintura-carimbo.png"),
                Action::Check("est_paint_mark"),
                Action::ImageDrag(stamp(152., 58.), stamp(182., 58.)),
                Action::Wait(3),
                Action::Check("est_stamp_aligned"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_shape_none"),
                Action::Click("Fixo"),
                Action::Wait(2),
                Action::ImageDrag(stamp(150., 100.), stamp(180., 100.)),
                Action::Wait(3),
                Action::Check("est_stamp_fixed"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_shape_none"),
                Action::PieceHold([40., 12.]),
                Action::Wait(3),
                Action::Check("est_stamp_piece_held"),
                Action::Screenshot("pintura-carimbo-peca.png"),
                Action::Release,
                Action::Wait(3),
                Action::Check("est_stamp_piece"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_shape_none"),
                // The first stroke too, and the brush as it was.
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Click("Alinhado"),
                Action::Wait(2),
                Action::EditValue("Raio", "2"),
                Action::Wait(2),
                Action::Key(Key::B, false),
                Action::Wait(2),
                Action::Check("est_tool_brush"),
                // Gerar da textura takes the place of the palette, and Ctrl+Z brings it back.
                Action::Click("Cor do pincel"),
                Action::Wait(3),
                Action::Check("est_paint_mark"),
                Action::Click("Gerar da textura"),
                Action::Wait(3),
                Action::Check("est_palette_generated"),
                Action::Screenshot("pintura-paleta-gerada.png"),
                Action::Click("Cor do pincel"),
                Action::Wait(2),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("est_palette_two"),
                // Preencher by face: the whole island of the face, and nothing of the others.
                Action::Click("Preencher"),
                Action::Wait(3),
                Action::Click("Preencher: vizinhos"),
                Action::Wait(3),
                Action::Check("est_fill_menu"),
                Action::Screenshot("pintura-preencher.png"),
                Action::Click("Face"),
                Action::Wait(3),
                Action::Check("est_paint_mark"),
                Action::PaintFace {
                    new: false,
                    image: true,
                },
                Action::Wait(4),
                Action::Check("est_face_filled"),
                Action::Screenshot("pintura-face.png"),
                // Só nas faces selecionadas: a wide stroke and a fill of the whole piece stay
                // inside the selected face.
                Action::Click("Selecionar faces"),
                Action::Wait(2),
                Action::PaintFace {
                    new: true,
                    image: true,
                },
                Action::Wait(3),
                Action::Check("est_face_selected"),
                Action::ClickControl("Só nas faces selecionadas"),
                Action::Wait(2),
                Action::Click("Pincel"),
                Action::Wait(3),
                Action::Check("est_lock_on"),
                Action::EditValue("Raio", "40"),
                Action::Wait(2),
                Action::Check("est_paint_mark"),
                Action::Paint,
                Action::Wait(4),
                Action::Check("est_locked_stroke"),
                Action::Screenshot("pintura-trava.png"),
                Action::Click("Cor do pincel"),
                Action::Wait(3),
                Action::ClickControl("#E9E4D4"),
                Action::Wait(2),
                Action::Click("Cor do pincel"),
                Action::Wait(2),
                Action::Click("Preencher"),
                Action::Wait(3),
                Action::Click("Preencher: face"),
                Action::Wait(3),
                Action::Click("Peça inteira"),
                Action::Wait(3),
                Action::Check("est_paint_mark"),
                Action::ImageClick([0.05, 0.05], Modifiers::NONE),
                Action::Wait(4),
                Action::Check("est_locked_fill"),
                Action::Screenshot("pintura-trava-peca.png"),
                Action::ClickControl("Só nas faces selecionadas"),
                Action::Wait(2),
                Action::Check("est_lock_off"),
                // Tamanho da textura: stretched, and Ctrl+Z brings the size back.
                Action::Click("Textura"),
                Action::Wait(3),
                Action::Click("Tamanho da textura…"),
                Action::Wait(4),
                Action::Check("est_resize_open"),
                Action::Screenshot("pintura-tamanho.png"),
                Action::EditValue("Tamanho", "512"),
                Action::Wait(3),
                Action::Check("est_paint_mark"),
                Action::Click("Aplicar"),
                Action::Wait(5),
                Action::Check("est_stretched"),
                Action::Screenshot("pintura-esticada.png"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("est_resize_undone"),
                // The area grows to the right: the UVs follow, in the same step of the undo.
                Action::Click("Textura"),
                Action::Wait(3),
                Action::Click("Tamanho da textura…"),
                Action::Wait(4),
                Action::Click("Mudar a área"),
                Action::Wait(3),
                Action::EditValue("Tamanho", "512"),
                Action::Wait(3),
                Action::Check("est_canvas_sentence"),
                Action::Screenshot("pintura-area.png"),
                Action::Check("est_paint_mark"),
                Action::Click("Aplicar"),
                Action::Wait(5),
                Action::Check("est_canvas_grown"),
                Action::Screenshot("pintura-area-maior.png"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("est_resize_undone"),
                // A cut that loses pixels the piece shows asks first.
                Action::Click("Textura"),
                Action::Wait(3),
                Action::Click("Tamanho da textura…"),
                Action::Wait(4),
                Action::Click("Mudar a área"),
                Action::Wait(3),
                Action::EditValue("Tamanho", "128"),
                Action::Wait(3),
                Action::Check("est_paint_mark"),
                Action::Click("Aplicar"),
                Action::Wait(4),
                Action::Check("est_cut_asks"),
                Action::Screenshot("pintura-corte.png"),
                Action::Click("Cancelar"),
                Action::Wait(3),
                Action::Check("est_resize_closed"),
                // Last, the options of Gradiente in a narrow window.
                Action::Key(Key::D, false),
                Action::Resize(Vec2::new(920., 600.)),
                Action::Check("est_gradient_narrow"),
                Action::Screenshot("pintura-gradiente-920.png"),
                Action::Click("Opções"),
                Action::Wait(3),
                Action::Check("est_gradient_menu"),
                Action::Screenshot("pintura-gradiente-920-opcoes.png"),
            ]);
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
    std::fs::write(output.join("native-estudio-3.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}

#[test]
#[ignore = "Native WGPU window: UV tab, island, face and point selection, box handles, paint that goes along, layouts and overlaps"]
#[cfg(target_os = "windows")]
fn native_estudio_uv_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("estudio/pacote-4");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-estudio-4-{}", new_id()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let path = root.join("project.oxy.json");
    let mut project = oxy_core::editing::blank_project("Estúdio: UV", SceneKind::ThreeD).unwrap();
    let mut textures = Vec::new();
    for (name, file) in [
        ("Atlas", "assets/atlas.png"),
        ("Atlas cheio", "assets/cheio.png"),
        ("Atlas do cano", "assets/cano.png"),
    ] {
        let id = new_id();
        project.assets.push(Asset {
            id: id.clone(),
            name: name.into(),
            kind: AssetKind::Texture,
            path: file.into(),
            model: None,
        });
        PaintImage::new(256, 256, TEXTURE_BASE)
            .unwrap()
            .save(&root.join(file))
            .unwrap();
        textures.push(id);
    }
    // A pipe of eight walls as Auto UV lays it out, with room to spare: ten islands, each
    // painted in two colours of its own, one above the other.
    let pipe = geometry::primitives::generate(Primitive::Cylinder, 8, Default::default()).unwrap();
    let faces: Vec<u32> = pipe.data().faces.iter().map(|face| face.id).collect();
    let pipe = geometry::uv::auto_layout(&pipe, &faces, [256, 256], Some(60.))
        .unwrap()
        .mesh;
    let mut painted = PaintImage::new(256, 256, TEXTURE_BASE).unwrap();
    for (at, face) in pipe.data().faces.iter().enumerate() {
        let corners = || {
            face.corners
                .iter()
                .map(|corner| glam::Vec2::from(corner.uv) * 256.)
        };
        let low = corners().fold(glam::Vec2::INFINITY, glam::Vec2::min);
        let high = corners().fold(glam::Vec2::NEG_INFINITY, glam::Vec2::max);
        let shade = 60 + 18 * at as u8;
        for y in low.y.floor() as u32..high.y.ceil() as u32 {
            let top = (y as f32) < (low.y + high.y) / 2.;
            let color = if top {
                [shade, 90, 200, 255]
            } else {
                [230, shade, 70, 255]
            };
            for x in low.x.floor() as u32..high.x.ceil() as u32 {
                painted.set_pixel(x, y, color);
            }
        }
    }
    painted.save(&root.join("assets/cano.png")).unwrap();
    // The atlas of the cube in the top-left of the image, each face in a cell of 64 pixels:
    // there is room at the right and below for the islands to move, grow and turn.
    let cube = geometry::primitives::generate(Primitive::Cube, 8, Default::default()).unwrap();
    let mut data = cube.data().clone();
    for corner in data.faces.iter_mut().flat_map(|face| &mut face.corners) {
        corner.uv = [
            (corner.uv[0] * 192.).round() / 256.,
            (corner.uv[1] * 128.).round() / 256.,
        ];
    }
    let roomy = geometry::EditableMesh::new(data).unwrap();
    // The faces alone on the image, and the middle of each, as fractions of the image.
    let singles: Vec<u32> = geometry::uv::islands(&roomy)
        .into_iter()
        .filter(|island| island.faces.len() == 1)
        .map(|island| island.faces[0])
        .collect();
    assert_eq!(
        singles.len(),
        3,
        "the atlas of a cube has three faces alone"
    );
    let middle = |face: u32| {
        let corners = &roomy.face(face).unwrap().corners;
        corners
            .iter()
            .map(|corner| glam::Vec2::from(corner.uv))
            .sum::<glam::Vec2>()
            / corners.len() as f32
    };
    let pixel = |x: f32, y: f32| [x / 256., y / 256.];
    let first = middle(singles[0]);
    let (second, third) = (middle(singles[1]), middle(singles[2]));
    // The first island goes from its cell to the corner (40, 150), in the free room: the drag
    // ends a fraction of a pixel off, and the snap takes it to the whole pixel.
    let corner = first * 256. - glam::Vec2::splat(32.);
    let away = first * 256. + glam::Vec2::new(40.3, 150.4) - corner;
    let onto = third + glam::Vec2::new(0.3, 0.4) / 256.;
    let mut piece = Entity::new("Peça", None);
    piece.mesh = Some(roomy);
    piece.material.texture = Some(textures[0].clone());
    // A ready-made cube, whose atlas fills its image, behind the first piece.
    let mut full = Entity::new("Cheia", Some(Primitive::Cube));
    full.parent = Some(piece.id.clone());
    full.transform.position = [0., 0., -3.];
    full.material.texture = Some(textures[1].clone());
    // The pipe, a piece of its own farther behind.
    let mut tube = Entity::new("Cano", None);
    tube.mesh = Some(pipe);
    tube.transform.position = [0., 0., -6.];
    tube.material.texture = Some(textures[2].clone());
    project.scenes[0].entities.extend([piece, full, tube]);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA Estúdio: UV",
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
            qa.uv_singles = singles;
            qa.actions = VecDeque::from([
                Action::SelectEntity("Peça"),
                Action::Click("Estúdio"),
                // A dot of paint in the middle of the first island, to follow it around.
                Action::Click("Pintura"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                Action::ImageClick(first.to_array(), Modifiers::NONE),
                Action::Wait(4),
                Action::Check("est_uv_painted"),
                Action::ClickControl("UV"),
                Action::Wait(4),
                Action::Check("est_uv_start"),
                Action::Screenshot("uv.png"),
                // A click on the image and a click on the piece select an island.
                Action::ImageClick(first.to_array(), Modifiers::NONE),
                Action::Wait(3),
                Action::Check("est_uv_island_image"),
                Action::Screenshot("uv-ilha.png"),
                Action::ComponentClick([0.5, 0.1, 0.1], false),
                Action::Wait(3),
                Action::Check("est_uv_island_piece"),
                Action::ImageClick(first.to_array(), Modifiers::NONE),
                Action::Wait(3),
                // A drag moves it by whole pixels, with its paint, in one step of the undo.
                Action::Check("est_uv_mark"),
                Action::ImageDrag(first.to_array(), pixel(away.x, away.y)),
                Action::Wait(4),
                Action::Check("est_uv_moved"),
                Action::Screenshot("uv-movida.png"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("est_uv_move_undone"),
                Action::Key(Key::Y, true),
                Action::Wait(4),
                Action::Check("est_uv_moved"),
                // The arrows, a pixel each.
                Action::Key(Key::ArrowRight, false),
                Action::Wait(2),
                Action::Key(Key::ArrowDown, false),
                Action::Wait(3),
                Action::Check("est_uv_nudged"),
                // Girar 90° twice, by the button and by R, and the two mirrors, by the button
                // and by V: the island and its paint are back where they were.
                Action::Check("est_uv_mark"),
                Action::ClickControl("Girar 90°"),
                Action::Wait(3),
                Action::Key(Key::R, false),
                Action::Wait(3),
                Action::Check("est_uv_turned"),
                Action::ClickControl("Espelhar ↔"),
                Action::Wait(3),
                Action::Key(Key::V, false),
                Action::Wait(3),
                Action::Check("est_uv_mirrored"),
                // The corner handle scales from the opposite corner, to lines between pixels.
                Action::ControlDrag("Alça UV: canto de baixo à direita", pixel(16., 8.)),
                Action::Wait(4),
                Action::Check("est_uv_scaled"),
                Action::Screenshot("uv-escala.png"),
                // The round handle turns around the middle of the box.
                Action::Check("est_uv_mark"),
                Action::UvTurn(30.),
                Action::Wait(4),
                Action::Check("est_uv_rotated"),
                Action::Screenshot("uv-giro.png"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("est_uv_undone"),
                // A number typed in the card moves the selection.
                Action::EditValue("Posição", "48"),
                Action::Wait(4),
                Action::Check("est_uv_card"),
                Action::Screenshot("uv-cartao.png"),
                // Without Mover a pintura junto the UVs slide and the pixels stay.
                Action::ClickControl("Mover a pintura junto"),
                Action::Wait(2),
                Action::Check("est_uv_carry_off"),
                Action::Check("est_uv_mark"),
                Action::ImageDrag(pixel(88., 187.), pixel(108.2, 187.)),
                Action::Wait(4),
                Action::Check("est_uv_slid"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("est_uv_undone"),
                Action::ClickControl("Mover a pintura junto"),
                Action::Wait(2),
                Action::Check("est_uv_carry_on"),
                // By face and by point: one point dragged takes its corner along.
                Action::ClickControl("Face"),
                Action::Wait(3),
                Action::Check("est_uv_face_mode"),
                Action::ClickControl("Ponto"),
                Action::Wait(3),
                Action::Check("est_uv_point_mode"),
                Action::Screenshot("uv-pontos.png"),
                Action::ImageClick(pixel(240., 240.), Modifiers::NONE),
                Action::Wait(3),
                Action::Check("est_uv_none"),
                Action::Check("est_uv_mark"),
                Action::ImageDrag(pixel(48., 151.), pixel(54.2, 156.4)),
                Action::Wait(4),
                Action::Check("est_uv_point_moved"),
                Action::Screenshot("uv-ponto.png"),
                Action::Key(Key::Num1, false),
                Action::Wait(3),
                Action::Check("est_uv_island_mode"),
                // Projetar da vista lays the face of the piece out as the camera sees it.
                Action::Key(Key::Num2, false),
                Action::Wait(2),
                Action::ComponentClick([0.5, 0.1, 0.1], false),
                Action::Wait(3),
                Action::Check("est_uv_face_piece"),
                Action::Check("est_uv_mark"),
                Action::ClickControl("Projetar da vista"),
                Action::Wait(4),
                Action::Check("est_uv_projected"),
                Action::Screenshot("uv-projetada.png"),
                // One island dragged onto another: the warning tells, shows and separates.
                Action::Key(Key::Num1, false),
                Action::Wait(2),
                Action::ImageClick(second.to_array(), Modifiers::NONE),
                Action::Wait(3),
                Action::ImageDrag(second.to_array(), onto.to_array()),
                Action::Wait(5),
                Action::Check("est_uv_overlap"),
                Action::Screenshot("uv-sobreposta.png"),
                Action::ImageClick(pixel(240., 240.), Modifiers::NONE),
                Action::Wait(3),
                Action::ClickControl("Mostrar"),
                Action::Wait(3),
                Action::Check("est_uv_shown"),
                Action::Check("est_uv_mark"),
                Action::ClickControl("Separar"),
                Action::Wait(5),
                Action::Check("est_uv_separated"),
                Action::Screenshot("uv-separada.png"),
                // On a texture that is full, Auto UV lays the face out smaller and says so; the
                // ready-made shape becomes a mesh in the same step.
                Action::SelectEntity("Cheia"),
                Action::Wait(4),
                Action::ClickControl("Face"),
                Action::Wait(2),
                Action::ImageClick([1. / 6., 0.25], Modifiers::NONE),
                Action::Wait(3),
                Action::Check("est_uv_full_face"),
                Action::Check("est_uv_mark"),
                Action::ClickControl("Auto UV"),
                Action::Wait(5),
                Action::Check("est_uv_auto"),
                Action::Screenshot("uv-auto.png"),
                // Desdobrar on a painted pipe, a piece the open model does not have: the arrow
                // opens the menu, a suggestion only sets the angle, and the click joins the
                // walls at the size they had, with their painting, in one step of the undo.
                Action::Click("Voltar à cena"),
                Action::SelectEntity("Cano"),
                Action::Click("Estúdio"),
                Action::ClickControl("UV"),
                Action::Wait(4),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                Action::Key(Key::A, true),
                Action::Wait(3),
                Action::Check("est_uv_mark"),
                Action::Check("est_uv_pipe"),
                Action::ClickControl("Opções do desdobrar"),
                Action::Wait(3),
                Action::Check("est_uv_unfold_menu"),
                Action::Screenshot("uv-desdobrar-menu.png"),
                Action::ClickControl("45°"),
                Action::Wait(3),
                Action::Check("est_uv_angle"),
                Action::ClickControl("Desdobrar"),
                Action::Wait(5),
                Action::Check("est_uv_unfolded"),
                Action::Screenshot("uv-desdobrar.png"),
                Action::Key(Key::Z, true),
                Action::Wait(4),
                Action::Check("est_uv_folded_again"),
                // Last, in a narrow window, the button and the field in the menu Opções.
                Action::Resize(Vec2::new(920., 600.)),
                Action::ClickControl("Opções"),
                Action::Wait(3),
                Action::Check("est_uv_unfold_narrow"),
                Action::Screenshot("uv-desdobrar-920-opcoes.png"),
                Action::ClickControl("Desdobrar"),
                Action::Wait(5),
                Action::Check("est_uv_unfolded"),
                Action::Screenshot("uv-desdobrar-920.png"),
            ]);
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
    std::fs::write(output.join("native-estudio-uv.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}

/// What a capture of the viewport shows of each way of drawing the pieces, in pixels.
#[derive(Debug, Default)]
struct DisplayPixels {
    /// The green of the piece's texture and of its child's material.
    painted: usize,
    /// The shaded grey of Sólido.
    grey: usize,
    /// The light edges of Aramado.
    wire: usize,
    /// The dark edges drawn over the pieces.
    edge: usize,
}
/// A way of drawing that fills the pieces covers more than this; lines, more than `LINES`;
/// what is not being drawn stays under `STRAY` (the status line, the disc of the axes) or,
/// for an exact colour, under `FEW`.
const FILLED: usize = 20_000;
const LINES: usize = 300;
const STRAY: usize = 6_000;
const FEW: usize = 50;
/// The piece as the Scene's camera shows it from afar: more than the green of its handles.
const SCENE_PIECE: usize = 1_500;
/// The texture of the display flow's piece and its reference picture, both of one colour.
const PAINT: [u8; 4] = [40, 200, 80, 255];
const REFERENCE: [u8; 4] = [200, 40, 160, 255];
const REFERENCE_HINT: &str = "Uma imagem por vista pronta, atrás da peça. Fica no Estúdio: não entra no jogo nem na exportação.";
const REFERENCE_NO_VIEW: &str =
    "Uma imagem de referência pertence a uma vista pronta. Escolha uma vista primeiro.";

fn near(pixel: [u8; 3], color: &[u8], margin: u8) -> bool {
    (0..3).all(|channel| pixel[channel].abs_diff(color[channel]) <= margin)
}

#[test]
#[ignore = "Native WGPU window: display modes, edges over the piece and the reference image of a view"]
#[cfg(target_os = "windows")]
fn native_estudio_display_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("estudio/pacote-2-exibicao");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-estudio-3-{}", new_id()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Estúdio: exibição", SceneKind::ThreeD).unwrap();
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Atlas".into(),
        kind: AssetKind::Texture,
        path: "assets/atlas.png".into(),
        model: None,
    });
    PaintImage::new(64, 64, PAINT)
        .unwrap()
        .save(&root.join("assets/atlas.png"))
        .unwrap();
    // An edited mesh with a texture and, as its child, a shape in a material colour: the edges
    // of the first are its own, those of the second are of the mesh the shape generates.
    let mut piece = Entity::new("Peça", None);
    piece.mesh =
        Some(geometry::primitives::generate(Primitive::Cube, 8, Default::default()).unwrap());
    piece.material.texture = Some(texture);
    let mut tip = Entity::new("Ponta", Some(Primitive::Cone));
    tip.parent = Some(piece.id.clone());
    tip.segments = 12;
    tip.dimensions = [0.6, 0.8, 0.6];
    tip.transform.position = [0., 0.9, 0.];
    tip.material.color = [0.2, 0.8, 0.3, 1.];
    project.scenes[0].entities.extend([piece, tip]);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    // The picture the person would pick, and a file that only has the name of one.
    PaintImage::new(64, 64, REFERENCE)
        .unwrap()
        .save(&root.join("referencia.png"))
        .unwrap();
    std::fs::write(root.join("anotacoes.png"), "isto não é uma imagem").unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA Estúdio: exibição",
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
            let menu = [
                Action::Click("Visualização"),
                // The menu is measured on its first frame.
                Action::Wait(3),
            ];
            let mut actions = vec![
                Action::SelectEntity("Peça"),
                Action::Click("Estúdio"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                // Textura is what the Studio always drew.
                Action::Check("est_display_default"),
                Action::Screenshot("display-texture.png"),
                Action::Check("est_texture_pixels"),
            ];
            actions.extend(menu.clone());
            actions.extend([
                Action::Check("est_display_menu"),
                Action::Screenshot("display-menu.png"),
                Action::ClickControl("Sólido"),
                Action::Wait(3),
                Action::Check("est_solid"),
                Action::Screenshot("display-solid.png"),
                Action::Check("est_solid_pixels"),
            ]);
            // Aramado draws the edges with the box unmarked, and the box is locked there.
            actions.extend(menu.clone());
            actions.extend([
                Action::ClickControl("Aramado"),
                Action::Wait(3),
                Action::Check("est_wire"),
                Action::Screenshot("display-wire.png"),
                Action::Check("est_wire_pixels"),
            ]);
            actions.extend(menu.clone());
            actions.extend([
                Action::Screenshot("display-wire-menu.png"),
                Action::Click("Arestas sobre a peça"),
                Action::Wait(3),
                Action::Check("est_edges_locked"),
            ]);
            // Arestas sobre a peça, over Sólido and over the painting.
            actions.extend(menu.clone());
            actions.extend([Action::ClickControl("Sólido"), Action::Wait(3)]);
            actions.extend(menu.clone());
            actions.extend([
                Action::Click("Arestas sobre a peça"),
                Action::Wait(3),
                Action::Check("est_edges_on"),
                Action::Screenshot("display-solid-edges.png"),
                Action::Check("est_edges_pixels"),
                Action::Wait(10),
                Action::Check("est_edges_cached"),
            ]);
            actions.extend(menu.clone());
            actions.extend([
                Action::ClickControl("Textura"),
                Action::Wait(3),
                Action::Check("est_texture_edges"),
                Action::Screenshot("display-texture-edges.png"),
                Action::Check("est_texture_edges_pixels"),
                Action::Check("est_edges_cached"),
            ]);
            actions.extend(menu.clone());
            actions.extend([Action::ClickControl("Sólido"), Action::Wait(3)]);
            actions.extend(menu.clone());
            actions.extend([
                Action::Click("Arestas sobre a peça"),
                Action::Wait(3),
                Action::Check("est_edges_off"),
                Action::Screenshot("display-solid-plain.png"),
                Action::Check("est_edges_off_pixels"),
                // The status line names the mode after the view.
                Action::Chord(Key::Num1, Modifiers::ALT),
                Action::Wait(3),
                Action::Check("est_chip_front_solid"),
            ]);
            // The reference image of the front view: refused, chosen, faded, hidden, removed.
            actions.extend(menu.clone());
            actions.extend([
                Action::Check("est_reference_empty"),
                Action::Screenshot("reference-empty-menu.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Check("est_reference_refused"),
                Action::Wait(3),
                Action::Check("est_reference_choose"),
                Action::Wait(3),
                Action::Check("est_reference_shown"),
                Action::Screenshot("reference-60.png"),
                Action::Check("est_reference_pixels_60"),
            ]);
            actions.extend(menu.clone());
            actions.extend([
                Action::Check("est_reference_menu"),
                Action::Screenshot("reference-menu.png"),
                Action::Check("est_reference_opacity_drag"),
                Action::Wait(4),
                Action::Check("est_reference_opacity_30"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Screenshot("reference-30.png"),
                Action::Check("est_reference_pixels_30"),
                Action::Chord(Key::Num0, Modifiers::ALT),
                Action::Wait(3),
                Action::Check("est_reference_perspective"),
                Action::Screenshot("reference-perspective.png"),
                Action::Check("est_reference_pixels_perspective"),
                Action::Chord(Key::Num0, Modifiers::ALT),
                Action::Wait(3),
                // Another view has no picture, and offers one of its own.
                Action::Chord(Key::Num3, Modifiers::ALT),
                Action::Wait(3),
                Action::Screenshot("reference-other-view.png"),
                Action::Check("est_reference_other_view"),
            ]);
            actions.extend(menu.clone());
            actions.extend([
                Action::Check("est_reference_empty_right"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Chord(Key::Num1, Modifiers::ALT),
                Action::Wait(3),
            ]);
            actions.extend(menu.clone());
            actions.extend([
                Action::Click("Mostrar"),
                Action::Wait(3),
                Action::Screenshot("reference-hidden.png"),
                Action::Check("est_reference_hidden"),
            ]);
            actions.extend(menu.clone());
            actions.extend([
                Action::Click("Mostrar"),
                Action::Wait(3),
                Action::Check("est_reference_visible"),
            ]);
            actions.extend(menu.clone());
            actions.extend([
                Action::ClickControl("Aramado"),
                Action::Wait(3),
                Action::Screenshot("reference-wire.png"),
                Action::Check("est_reference_wire_pixels"),
                // The Scene, with Aramado and the picture still chosen in the Studio.
                Action::Click("Voltar à cena"),
                Action::Wait(3),
                Action::Screenshot("scene-untouched.png"),
                Action::Check("est_scene_untouched"),
                Action::Click("Estúdio"),
                Action::Wait(3),
                Action::Chord(Key::Num1, Modifiers::ALT),
                Action::Wait(3),
            ]);
            actions.extend(menu.clone());
            actions.extend([
                Action::Click("Remover"),
                Action::Wait(3),
                Action::Screenshot("reference-removed.png"),
                Action::Check("est_reference_removed"),
            ]);
            actions.extend(menu);
            actions.extend([
                Action::Check("est_reference_empty"),
                Action::Key(Key::Escape, false),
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
    std::fs::write(output.join("native-estudio-3.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}

/// The piece the pieces flow opens in the Studio, the part Separar takes from it and the image
/// the piece is painted on.
const BOX: &str = "Caixa";
const PART: &str = "Caixa (parte)";
const BOX_TEXTURE: &str = "Pintura da caixa";
/// Faces of a torus of 16 segments and 8 sides, and of an icosphere of 3 subdivisions.
const TORUS_FACES: usize = 16 * 8;
const BALL_FACES: usize = 320;

impl NativeQa {
    fn piece(&self, name: &str) -> Result<&Entity, String> {
        self.editor
            .scene()
            .entities
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| format!("Peça ausente: {name}"))
    }
    fn piece_faces(&self, name: &str) -> Result<usize, String> {
        let mesh = self.piece(name)?.mesh.as_ref();
        Ok(mesh
            .ok_or_else(|| format!("{name} deveria ser uma malha"))?
            .data()
            .faces
            .len())
    }
    fn pieces(&self) -> Vec<&str> {
        let entities = &self.editor.scene().entities;
        entities.iter().map(|e| e.name.as_str()).collect()
    }
    /// The piece called `name` is the one selected, alone.
    fn piece_selected(&self, name: &str) -> Result<(), String> {
        let id = &self.piece(name)?.id;
        ensure(
            self.editor.selected.as_ref() == Some(id) && self.editor.selection.ids == [id.clone()],
            &format!("{name} deveria ser a peça selecionada"),
        )
    }
    /// `steps` steps of the undo since `pec_mark`, with no operation left open.
    fn piece_steps(&self, steps: usize) -> Result<(), String> {
        let undo = self.editor.qa_mesh_info().3;
        ensure(
            !self.editor.mesh_operation_active(),
            "Não deveria sobrar operação aberta",
        )?;
        ensure(
            undo == self.undo_mark + steps,
            &format!(
                "Esperados {steps} passos de desfazer desde a marca {}: há {undo}",
                self.undo_mark
            ),
        )
    }
    fn console_says(&self, part: &str) -> bool {
        self.editor
            .console
            .messages
            .iter()
            .any(|m| m.contains(part))
    }
    /// The shape just created: of this kind, a child of the piece open in the Studio, selected,
    /// still parametric, in one step of the undo.
    fn new_shape(&self, name: &str, kind: Primitive) -> Result<&Entity, String> {
        self.piece_selected(name)?;
        self.piece_steps(1)?;
        let shape = self.piece(name)?;
        ensure(
            shape.primitive == Some(kind) && shape.mesh.is_none(),
            &format!("{name} deveria ser a forma {kind:?}: {:?}", shape.primitive),
        )?;
        ensure(
            shape.parent.as_ref() == Some(&self.piece(BOX)?.id),
            &format!("{name} deveria ficar dentro da peça aberta no Estúdio"),
        )?;
        Ok(shape)
    }
    /// Caixa is whole and alone with its part gone, on the image it had, and selected.
    fn box_joined(&self) -> Result<(), String> {
        ensure(
            self.pieces() == [BOX],
            &format!("Só a Caixa deveria ficar: {:?}", self.pieces()),
        )?;
        ensure(
            self.piece_faces(BOX)? == 6,
            &format!(
                "A Caixa unida deveria ter 6 faces: {}",
                self.piece_faces(BOX)?
            ),
        )?;
        let texture = self.piece(BOX)?.material.texture.as_ref();
        let name = texture
            .and_then(|id| self.editor.state.project.asset(id))
            .map(|asset| asset.name.as_str());
        ensure(
            name == Some(BOX_TEXTURE),
            &format!("As duas metades deveriam voltar à textura da Caixa: {name:?}"),
        )?;
        self.piece_selected(BOX)?;
        ensure(
            self.console_says("2 peças unidas em Caixa."),
            "O Console deveria dizer quantas peças foram unidas",
        )
    }
    pub(super) fn check_pieces(&mut self, label: &str) -> Result<(), String> {
        match label {
            "pec_mark" => {
                self.undo_mark = self.editor.qa_mesh_info().3;
                Ok(())
            }
            "pec_start" => {
                ensure(self.pieces() == [BOX], "O fluxo começa só com a Caixa")?;
                ensure(
                    self.editor.studio.focus.as_ref() == Some(&self.piece(BOX)?.id),
                    "A Caixa deveria ser o objeto aberto no Estúdio",
                )
            }
            "pec_menu" => self.studio_menu_order(&[
                "PEÇA",
                "Espelhar geometria…",
                "Dar espessura…",
                "Separar em nova peça",
                "TODAS AS OPERAÇÕES",
            ]),
            "pec_separated" => {
                self.piece_steps(1)?;
                ensure(
                    self.pieces() == [BOX, PART],
                    &format!(
                        "A parte deveria vir logo depois da Caixa: {:?}",
                        self.pieces()
                    ),
                )?;
                self.piece_selected(PART)?;
                let (whole, part) = (self.piece(BOX)?, self.piece(PART)?);
                // The Caixa is what the Studio has open: beside it the part would leave the model.
                ensure(
                    part.parent.as_ref() == Some(&whole.id),
                    "A parte deveria ficar dentro da Caixa, o objeto aberto no Estúdio",
                )?;
                ensure(
                    part.transform == Transform::default(),
                    "A parte não deveria ter transformação própria",
                )?;
                ensure(
                    (self.piece_faces(BOX)?, self.piece_faces(PART)?) == (5, 1),
                    "Uma face deveria ter saído da Caixa para a parte",
                )?;
                let (own, copy) = (
                    whole.material.texture.as_ref().ok_or("Caixa sem textura")?,
                    part.material.texture.as_ref().ok_or("Parte sem textura")?,
                );
                let images = &self.editor.state.images;
                ensure(own != copy, "A parte deveria pintar numa cópia da textura")?;
                ensure(
                    images.get(own).is_some() && images.get(own) == images.get(copy),
                    "A cópia deveria ter os pixels da textura da Caixa",
                )?;
                ensure(
                    self.editor.state.project.assets.len() == 2,
                    "A cópia deveria estar na Biblioteca",
                )?;
                // The new piece is edited in the mode the person was in, with nothing selected.
                let (mode, selected, ..) = self.editor.qa_mesh_info();
                ensure(
                    mode == Mode::Face && selected == 0,
                    "A nova peça deveria abrir no modo Face, sem faces selecionadas",
                )?;
                ensure(
                    self.studio_shows("1 face virou a peça Caixa (parte)"),
                    "A linha de status deveria dizer o que a separação fez",
                )
            }
            "pec_separate_undone" => {
                self.piece_steps(0)?;
                ensure(
                    self.pieces() == [BOX] && self.piece_faces(BOX)? == 6,
                    "Um Ctrl+Z deveria devolver a Caixa inteira e tirar a parte",
                )?;
                ensure(
                    self.editor.state.project.assets.len() == 1,
                    "Um Ctrl+Z deveria tirar também a cópia da textura",
                )
            }
            "pec_all_faces" => {
                let (mode, selected, ..) = self.editor.qa_mesh_info();
                ensure(
                    mode == Mode::Face && selected == 6,
                    &format!("Ctrl+A deveria selecionar as 6 faces: {selected} em {mode:?}"),
                )
            }
            "pec_whole_refused" => {
                self.piece_steps(0)?;
                ensure(
                    self.pieces() == [BOX] && self.piece_faces(BOX)? == 6,
                    "A peça inteira não pode ser separada",
                )?;
                ensure(
                    self.console_says("A seleção é a peça inteira"),
                    "A recusa deveria dizer que a seleção é a peça inteira",
                )
            }
            "pec_context" => ensure(
                self.studio_shown("Unir peças") && self.studio_shown("Ctrl+J"),
                "Com duas peças selecionadas, o menu da Hierarquia deveria oferecer Unir peças, com Ctrl+J",
            ),
            "pec_context_single" => ensure(
                self.studio_shown("Renomear  F2") && !self.studio_shown("Unir peças"),
                "Com uma peça só, o menu da Hierarquia não oferece Unir peças",
            ),
            "pec_joined" => {
                self.piece_steps(1)?;
                self.box_joined()?;
                // The copy made for the part stays in the Library; nothing new was needed.
                ensure(
                    self.editor.state.project.assets.len() == 2,
                    "A união das duas metades não deveria criar outra textura",
                )
            }
            "pec_join_undone" => {
                self.piece_steps(0)?;
                ensure(
                    self.pieces() == [BOX, PART]
                        && (self.piece_faces(BOX)?, self.piece_faces(PART)?) == (5, 1),
                    "Um Ctrl+Z deveria devolver as duas peças",
                )
            }
            "pec_shapes_menu" => {
                self.studio_menu_order(&[
                    "Cubo",
                    "Esfera",
                    "Cilindro",
                    "Plano",
                    "Pirâmide",
                    "Cone",
                    "Tubo",
                    "Toro",
                    "Disco",
                    "Icosfera",
                    "Cubo chanfrado",
                    "Grupo vazio",
                ])?;
                // The board marks the four new ones for its reader; the menu does not.
                ensure(
                    !self.studio_shown("nova"),
                    "A nota do protótipo não faz parte do menu",
                )
            }
            "pec_torus_card" | "pec_bevel_card" => {
                let (title, fields): (_, &[&str]) = if label == "pec_torus_card" {
                    (
                        "Nova forma · Toro",
                        &["Raio externo", "Raio do tubo", "Segmentos", "Lados do tubo"],
                    )
                } else {
                    (
                        "Nova forma · Cubo chanfrado",
                        &[
                            "Largura X",
                            "Altura Y",
                            "Profundidade Z",
                            "Chanfro",
                            "Segmentos do chanfro",
                        ],
                    )
                };
                ensure(
                    self.editor.mesh_operation_active() && self.studio_shown(title),
                    &format!("O cartão deveria estar aberto em prévia: {title}"),
                )?;
                for field in fields {
                    ensure(
                        self.studio_shown(field),
                        &format!("O cartão deveria ter o campo {field}"),
                    )?;
                }
                Ok(())
            }
            "pec_torus" => {
                let torus = self.new_shape("Toro", Primitive::Torus)?;
                let parameters = geometry::primitives::Parameters::for_entity(torus);
                // A tube of 0,2 m in a ring of 0,5 m: the piece is as tall as the tube is thick.
                ensure(
                    torus.segments == 16
                        && (torus.dimensions[1] - 0.4).abs() < 1e-4
                        && (parameters.wall_fraction - 0.8).abs() < 1e-4,
                    &format!(
                        "Toro com tubo de 0,2 m: dimensões {:?}, tubo {}",
                        torus.dimensions, parameters.wall_fraction
                    ),
                )
            }
            "pec_disc" => {
                let disc = self.new_shape("Disco", Primitive::Disc)?;
                ensure(disc.segments == 16, "O Disco começa com 16 lados")
            }
            "pec_icosphere" => {
                let ball = self.new_shape("Icosfera", Primitive::Icosphere)?;
                let parameters = geometry::primitives::Parameters::for_entity(ball);
                ensure(
                    parameters.subdivisions == 3,
                    &format!("Icosfera com 3 subdivisões: {}", parameters.subdivisions),
                )
            }
            "pec_beveled" => {
                let cube = self.new_shape("Cubo chanfrado", Primitive::BeveledCube)?;
                let parameters = geometry::primitives::Parameters::for_entity(cube);
                ensure(
                    parameters
                        .bevel
                        .iter()
                        .all(|part| (part - 0.2).abs() < 1e-4),
                    &format!("Chanfro de 0,2 m num cubo de 1 m: {:?}", parameters.bevel),
                )
            }
            "pec_converted" => {
                self.piece_steps(1)?;
                self.piece_selected("Icosfera")?;
                let ball = self.piece("Icosfera")?;
                ensure(
                    ball.primitive.is_none() && self.piece_faces("Icosfera")? == BALL_FACES,
                    "A Icosfera convertida deveria ser uma malha de 320 faces",
                )
            }
            "pec_join_refused" => {
                self.piece_steps(0)?;
                ensure(
                    self.pieces().len() == 5 && self.piece_faces(BOX)? == 6,
                    &format!("A união recusada não muda nada: {:?}", self.pieces()),
                )?;
                // The same words go to the notice on the screen, which the capture keeps.
                ensure(
                    self.console_says("Caixa é o pai de Toro, a peça que fica")
                        && self.console_says("Selecione Caixa primeiro"),
                    "A recusa deveria dizer que a Caixa é o pai e o que fazer",
                )?;
                ensure(
                    self.editor.unread_notices() > 0,
                    "A recusa deveria aparecer como aviso",
                )
            }
            "pec_joined_shapes" => {
                self.piece_steps(1)?;
                ensure(
                    self.pieces() == [BOX, "Disco", "Cubo chanfrado"],
                    &format!(
                        "O Toro e a Icosfera deveriam ter entrado na Caixa: {:?}",
                        self.pieces()
                    ),
                )?;
                let faces = self.piece_faces(BOX)?;
                ensure(
                    faces == 6 + TORUS_FACES + BALL_FACES,
                    &format!("A Caixa deveria ter as faces das três peças: {faces}"),
                )?;
                self.piece_selected(BOX)?;
                // A painted piece and two of a plain colour: one new image for the three, with
                // the colours painted in under a white material.
                let material = &self.piece(BOX)?.material;
                let asset = material
                    .texture
                    .as_ref()
                    .and_then(|id| self.editor.state.project.asset(id))
                    .ok_or("A Caixa unida deveria ter uma textura")?;
                ensure(
                    asset.name == "Pintura unida · Caixa" && material.color == [1.; 4],
                    &format!("Textura {} e cor {:?}", asset.name, material.color),
                )?;
                ensure(
                    self.console_says("3 peças unidas em Caixa.")
                        && self.console_says("As pinturas foram para a textura nova"),
                    "O Console deveria contar a união e a textura nova",
                )
            }
            "pec_shapes_back" => {
                self.piece_steps(0)?;
                ensure(
                    self.pieces().len() == 5 && self.piece_faces(BOX)? == 6,
                    &format!(
                        "Um Ctrl+Z deveria devolver as três peças: {:?}",
                        self.pieces()
                    ),
                )?;
                let texture = self.piece(BOX)?.material.texture.as_ref();
                let name = texture
                    .and_then(|id| self.editor.state.project.asset(id))
                    .map(|asset| asset.name.as_str());
                ensure(
                    name == Some(BOX_TEXTURE) && self.piece("Toro")?.primitive.is_some(),
                    "A Caixa volta à textura dela e o Toro volta a ser forma",
                )
            }
            _ => Err(format!("Verificação das peças desconhecida: {label}")),
        }
    }
}

#[test]
#[ignore = "Native WGPU window: the four new shapes, Separar em nova peça and Unir peças"]
#[cfg(target_os = "windows")]
fn native_estudio_pieces_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("estudio/pacote-2-pecas");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-estudio-4-{}", new_id()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Estúdio: peças", SceneKind::ThreeD).unwrap();
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: BOX_TEXTURE.into(),
        kind: AssetKind::Texture,
        path: "assets/caixa.png".into(),
        model: None,
    });
    PaintImage::new(64, 64, PAINT)
        .unwrap()
        .save(&root.join("assets/caixa.png"))
        .unwrap();
    // One painted cube, alone: what the Studio opens, and the piece every other joins.
    let mut piece = Entity::new(BOX, None);
    piece.mesh =
        Some(geometry::primitives::generate(Primitive::Cube, 8, Default::default()).unwrap());
    piece.material.texture = Some(texture);
    piece.material.color = [1.; 4];
    project.scenes[0].entities.push(piece);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA Estúdio: peças",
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
            // Ctrl as Windows reports it.
            let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
            let separate = [
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Separar em nova peça"),
                Action::Wait(4),
            ];
            let both = [
                Action::SelectEntity(BOX),
                Action::Wait(2),
                Action::ControlSelect(PART),
                Action::Wait(2),
            ];
            let mut actions = vec![
                Action::SelectEntity(BOX),
                Action::Click("Estúdio"),
                Action::Click("Visualização"),
                Action::Click("Enquadrar seleção"),
                Action::Wait(3),
                Action::Check("pec_start"),
                // Separar em nova peça: one face of the cube, from the Malha menu.
                Action::Key(Key::Num2, false),
                Action::Wait(2),
                Action::ComponentClick(SIDE_FACE, false),
                Action::Wait(3),
                Action::Check("pec_mark"),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Check("pec_menu"),
                Action::Screenshot("separate-menu.png"),
                Action::Click("Separar em nova peça"),
                Action::Wait(4),
                Action::Check("pec_separated"),
                Action::Screenshot("separated.png"),
                // One Ctrl+Z gives the piece, the scene and the images back.
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("pec_separate_undone"),
                // The whole piece selected is refused, with what to do.
                Action::SelectEntity(BOX),
                Action::Wait(2),
                Action::Key(Key::A, true),
                Action::Wait(2),
                Action::Check("pec_all_faces"),
            ];
            actions.extend(separate.clone());
            actions.extend([
                Action::Check("pec_whole_refused"),
                Action::Screenshot("separate-refused.png"),
                Action::ComponentClick(SIDE_FACE, false),
                Action::Wait(3),
            ]);
            actions.extend(separate);
            actions.extend([
                Action::Check("pec_separated"),
                // Unir peças from the Hierarchy's menu: the Caixa first, so the part enters it.
                Action::Check("pec_mark"),
                Action::ContextEntity(PART),
                Action::Wait(3),
                Action::Check("pec_context_single"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
            ]);
            actions.extend(both.clone());
            actions.extend([
                Action::ContextEntity(BOX),
                Action::Wait(3),
                Action::Check("pec_context"),
                Action::Screenshot("join-menu.png"),
                Action::Click("Unir peças"),
                Action::Wait(4),
                Action::Check("pec_joined"),
                Action::Screenshot("joined.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("pec_join_undone"),
            ]);
            // And by Ctrl+J.
            actions.extend(both);
            actions.extend([
                Action::Chord(Key::J, ctrl),
                Action::Wait(4),
                Action::Check("pec_joined"),
                // The four new shapes, each inside the piece the Studio has open.
                Action::Check("pec_mark"),
                Action::Click("+ Objeto"),
                Action::Wait(3),
                Action::Check("pec_shapes_menu"),
                Action::Screenshot("shapes-menu.png"),
                Action::Click("Toro"),
                Action::Wait(3),
                Action::Check("pec_torus_card"),
                Action::Screenshot("torus-card.png"),
                Action::EditValue("Raio do tubo", "0.2"),
                Action::Wait(3),
                Action::Check("pec_torus"),
                Action::SelectEntity(BOX),
                Action::Wait(2),
                Action::Check("pec_mark"),
                Action::Click("+ Objeto"),
                Action::Click("Disco"),
                Action::Wait(3),
                Action::Key(Key::Enter, false),
                Action::Wait(3),
                Action::Check("pec_disc"),
                Action::SelectEntity(BOX),
                Action::Wait(2),
                Action::Check("pec_mark"),
                Action::Click("+ Objeto"),
                Action::Click("Icosfera"),
                Action::Wait(3),
                Action::EditValue("Subdivisões", "3"),
                Action::Wait(3),
                Action::Check("pec_icosphere"),
                // Converted, it is a mesh like any other.
                Action::Check("pec_mark"),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Converter em malha editável"),
                Action::Wait(3),
                Action::Check("pec_converted"),
                Action::SelectEntity(BOX),
                Action::Wait(2),
                Action::Check("pec_mark"),
                Action::Click("+ Objeto"),
                Action::Click("Cubo chanfrado"),
                Action::Wait(3),
                Action::Check("pec_bevel_card"),
                Action::Screenshot("bevel-card.png"),
                Action::EditValue("Chanfro", "0.2"),
                Action::Wait(3),
                Action::Check("pec_beveled"),
                Action::Screenshot("new-shapes.png"),
                // A piece cannot enter the mesh of its own child: the refusal says what to do.
                Action::Check("pec_mark"),
                Action::SelectEntity("Toro"),
                Action::Wait(2),
                Action::ControlSelect(BOX),
                Action::Wait(2),
                Action::Chord(Key::J, ctrl),
                Action::Wait(4),
                Action::Check("pec_join_refused"),
                Action::Screenshot("join-refused.png"),
                // The Caixa first: the shapes become mesh and the paintings one image.
                Action::SelectEntity(BOX),
                Action::Wait(2),
                Action::ControlSelect("Toro"),
                Action::Wait(2),
                Action::ControlSelect("Icosfera"),
                Action::Wait(2),
                Action::Chord(Key::J, ctrl),
                Action::Wait(4),
                Action::Check("pec_joined_shapes"),
                Action::Screenshot("joined-shapes.png"),
                Action::Key(Key::Z, true),
                Action::Wait(3),
                Action::Check("pec_shapes_back"),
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
    std::fs::write(output.join("native-estudio-4.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}
