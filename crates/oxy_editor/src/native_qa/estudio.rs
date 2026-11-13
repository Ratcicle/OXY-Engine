//! The Studio without its old blocks: a vertex moves, the brush erases and keeps its strength,
//! the collider stays out of the way, the timeline answers to the keyboard and the piece can be
//! seen from each side with no perspective. A second flow selects loops and connected parts and
//! welds, dissolves, copies, mirrors and thickens the mesh from the Malha menu and its keys.
//! A third draws the piece without its painting, as its edges and with them over it, and puts
//! a reference image behind it in a ready-made view. A fourth separates faces into a new piece,
//! joins pieces back by the Hierarchy's menu and by Ctrl+J, and adds the four new shapes.
use super::*;
use crate::app::StudioBackdrop;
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
                self.surface
                    .texts
                    .iter()
                    .any(|t| t.text.contains("A Borracha faz o mesmo")),
                "A paleta deveria explicar o Transparente e a Borracha",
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
                        .any(|t| t.text == "Borracha · raio 7.0 px"),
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
                // Espelhar geometria, in Object mode. The cut lies on the mirror, so the weld
                // is refused: the card says why and stays, Enter included, until the weld goes.
                Action::Key(Key::Num1, false),
                Action::Wait(3),
                Action::Check("est_mark"),
                Action::Click("Malha"),
                Action::Wait(3),
                Action::Click("Espelhar geometria…"),
                Action::Wait(4),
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
                Action::ClickControl("Soldar no plano"),
                Action::Wait(3),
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
