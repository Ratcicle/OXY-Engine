//! Desenhar curva: refused with no piece open, then a guitar body traced as a mirrored half
//! over a reference photo in the Frente view, see-through over the photo in Textura and Sólido
//! and solid out of the view, V, Shift+click, a point dragged and Ctrl+Z inside the tool, the
//! tab of the middle line, a crossing shown red with Aplicar held back, Aplicar making a
//! "Placa" inside the open piece in one step, the Anéis fill, a Torno vase, a closed silhouette
//! cut at the axis, "Reabrir a última curva", Esc leaving the undo as it was, and a profile
//! applied Solta: beside the Violão, opened in the Studio, the Violão back after Ctrl+Z and
//! the piece again after Ctrl+Y, and two loose pieces in a row undone back to the Violão.
use super::*;
use oxy_core::geometry::EditableMesh;

/// The piece the Studio opens: a group with a neck above the body and a mark below it, so that
/// the photo, placed around the group, takes in the whole guitar and nothing covers the body.
const GUITAR: &str = "Violão";
/// The right half of a guitar body, top to bottom, in plane coordinates: the first click a
/// little off the middle line, as a hand puts it, and the last one on it.
const HALF: [[f32; 2]; 7] = [
    [0.004, 0.25],
    [0.08, 0.22],
    [0.15, 0.12],
    [0.10, 0.0],
    [0.19, -0.12],
    [0.14, -0.22],
    [0., -0.26],
];
/// A vase profile from the axis up: five clicks, the second made a Canto.
const VASE: [[f32; 2]; 5] = [
    [0., -0.2],
    [0.1, -0.18],
    [0.12, -0.05],
    [0.07, 0.1],
    [0.09, 0.2],
];
/// A whole silhouette across the axis.
const SILHOUETTE: [[f32; 2]; 4] = [[-0.1, 0.1], [-0.12, -0.1], [0.12, -0.1], [0.1, 0.1]];
/// The photo: an orange guitar on a light background.
const PHOTO: &str = "violao.png";
const BODY: [u8; 4] = [235, 120, 40, 255];
const BACKGROUND: [u8; 4] = [225, 215, 190, 255];
const PHOTO_SIZE: u32 = 256;
/// The picture's side, as the editor places it: 1,2 times the taller side of the group (from
/// -0,425 m to 0,55 m).
const PHOTO_SIDE: f32 = 1.2 * 0.975;
const NO_PIECE: &str = "Abra uma peça no Estúdio antes de desenhar uma curva.";
const CROSSING: &str = "O contorno cruza ou toca a si mesmo; mova ou tire um ponto.";
const CLOSE: f32 = 1e-4;

/// The whole outline of the half and its mirror, as a polygon in plane coordinates.
fn body_polygon() -> Vec<glam::Vec2> {
    let right = HALF.iter().map(|p| glam::Vec2::from(*p));
    let left = HALF.iter().rev().map(|p| glam::Vec2::new(-p[0], p[1]));
    right.chain(left).collect()
}
fn inside(polygon: &[glam::Vec2], p: glam::Vec2) -> bool {
    let mut inside = false;
    let n = polygon.len();
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}
/// The photo of the flow: the body, a little larger than the outline traced on it.
fn photo() -> PaintImage {
    let mut image = PaintImage::new(PHOTO_SIZE, PHOTO_SIZE, BACKGROUND).unwrap();
    let body: Vec<glam::Vec2> = body_polygon().into_iter().map(|p| p * 1.05).collect();
    for v in 0..PHOTO_SIZE {
        for u in 0..PHOTO_SIZE {
            let at = glam::Vec2::new(
                ((u as f32 + 0.5) / PHOTO_SIZE as f32 - 0.5) * PHOTO_SIDE,
                (0.5 - (v as f32 + 0.5) / PHOTO_SIZE as f32) * PHOTO_SIDE,
            );
            if inside(&body, at) {
                let i = ((v * PHOTO_SIZE + u) * 4) as usize;
                image.pixels[i..i + 4].copy_from_slice(&BODY);
            }
        }
    }
    image
}
/// Edges of `mesh` with one face: the open border.
fn boundary_edges(mesh: &EditableMesh) -> usize {
    let mut uses = std::collections::HashMap::new();
    for face in &mesh.data().faces {
        let n = face.corners.len();
        for i in 0..n {
            let (a, b) = (face.corners[i].vertex, face.corners[(i + 1) % n].vertex);
            *uses.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    uses.values().filter(|&&n| n == 1).count()
}
fn counts(mesh: &EditableMesh) -> (usize, usize) {
    (mesh.data().faces.len(), mesh.data().vertices.len())
}
/// A pixel of the photo's body, as it shows through: clearly orange.
fn orange(pixel: [u8; 3]) -> bool {
    let [r, g, b] = pixel.map(i32::from);
    r > b + 50 && r > g + 25
}

impl NativeQa {
    fn curve(&self) -> Result<crate::app::QaCurve, String> {
        let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
        self.editor
            .qa_curve(rect)
            .ok_or("Nenhuma curva em desenho".into())
    }
    /// The curve has these many points, samples, faces and vertices.
    fn curve_counts(
        &self,
        points: usize,
        samples: usize,
        faces: usize,
        vertices: usize,
    ) -> Result<crate::app::QaCurve, String> {
        let curve = self.curve()?;
        let mesh = curve.result.as_ref().ok_or_else(|| {
            format!(
                "A curva deveria ter resultado: {:?} {:?}",
                curve.error, curve.waiting
            )
        })?;
        let found = (
            curve.points.len(),
            curve.outline.len(),
            counts(mesh).0,
            counts(mesh).1,
        );
        ensure(
            found == (points, samples, faces, vertices),
            &format!(
                "Pontos, amostras, faces e vértices: {found:?}, esperados {:?}",
                (points, samples, faces, vertices)
            ),
        )?;
        Ok(curve)
    }
    fn curve_points(&self) -> Result<Vec<glam::Vec2>, String> {
        Ok(self.curve()?.points.iter().map(|(p, _)| *p).collect())
    }
    /// The project's undo is as it was at the mark, with the drawing's step still pending.
    fn curve_undo_kept(&self) -> Result<(), String> {
        let (undo, pending, _) = self.editor.qa_history();
        ensure(
            undo == self.undo_mark && pending,
            &format!(
                "O desfazer do projeto não muda enquanto se desenha: {undo} (marca {}), pendente {pending}",
                self.undo_mark
            ),
        )
    }
    /// The share of the pixels well inside the outline, in the capture `name`, that show the
    /// photo's orange body, the outline taken from the curve as the camera sees it now.
    fn curve_orange_inside(&self, name: &str) -> Result<f32, String> {
        let curve = self.curve()?;
        let (origin, right, up, _) = curve.frame.ok_or("A curva não tem plano")?;
        let rect = self.surface.native_viewport.ok_or("Viewport ausente")?;
        let ppp = self.surface.pixels_per_point;
        let centre = curve.outline.iter().sum::<glam::Vec2>() / curve.outline.len().max(1) as f32;
        // Well inside: the outline brought 60% of the way toward its middle.
        let polygon: Vec<glam::Vec2> = curve
            .outline
            .iter()
            .map(|p| {
                let p = centre + (*p - centre) * 0.6;
                let world = origin + right * p.x + up * p.y;
                oxy_render::collider_debug::project(&self.editor.camera, rect, world)
                    .map(|s| glam::Vec2::new(s.x * ppp, s.y * ppp))
                    .ok_or("Contorno fora da câmera")
            })
            .collect::<Result<_, _>>()?;
        let image = image::open(self.output.join(name))
            .map_err(|error| error.to_string())?
            .to_rgba8();
        let (low, high) = polygon.iter().fold(
            (
                glam::Vec2::splat(f32::INFINITY),
                glam::Vec2::splat(f32::NEG_INFINITY),
            ),
            |(low, high), p| (low.min(*p), high.max(*p)),
        );
        let (mut all, mut seen) = (0, 0);
        for y in (low.y.max(0.) as u32..high.y.min(image.height() as f32) as u32).step_by(2) {
            for x in (low.x.max(0.) as u32..high.x.min(image.width() as f32) as u32).step_by(2) {
                if !inside(&polygon, glam::Vec2::new(x as f32, y as f32)) {
                    continue;
                }
                all += 1;
                let pixel = image.get_pixel(x, y).0;
                if orange([pixel[0], pixel[1], pixel[2]]) {
                    seen += 1;
                }
            }
        }
        ensure(
            all > 200,
            &format!("Poucos pixels dentro do contorno: {all}"),
        )?;
        Ok(seen as f32 / all as f32)
    }
    fn curve_piece(&self, name: &str) -> Result<&Entity, String> {
        self.piece(name)
    }
    /// `count` loose pieces since the mark, the newest open in the Studio and selected.
    fn curve_loose_shown(&self, count: usize) -> Result<(), String> {
        ensure(
            self.editor.scene().entities.len() == self.initial_entities + count,
            &format!("{count} peça(s) solta(s) desde a marca"),
        )?;
        let focus = self
            .editor
            .studio
            .focus
            .clone()
            .ok_or("O Estúdio deveria mostrar a peça solta")?;
        let piece = self
            .editor
            .scene()
            .entity(&focus)
            .ok_or("A peça aberta deveria existir")?;
        ensure(
            piece.name == "Torneado" && piece.parent.is_none(),
            &format!(
                "O Estúdio deveria mostrar o Torneado solto, não {} sob {:?}",
                piece.name, piece.parent
            ),
        )?;
        ensure(
            self.editor.selected.as_deref() == Some(focus.as_str()),
            "A peça solta fica selecionada",
        )
    }
    pub(super) fn check_studio_curves(&mut self, label: &str) -> Result<(), String> {
        match label {
            "est_curve_mark" => {
                self.undo_mark = self.editor.qa_history().0;
                self.initial_entities = self.editor.scene().entities.len();
                Ok(())
            }
            "est_curve_no_piece" => {
                ensure(
                    self.editor.studio.focus.is_none() && !self.editor.curve_active(),
                    "Sem peça aberta no Estúdio, a curva não começa",
                )?;
                ensure(
                    self.editor.console.messages.iter().any(|m| m == NO_PIECE),
                    &format!("A recusa deveria dizer: {NO_PIECE}"),
                )
            }
            "est_curve_photo" => {
                let path = self.studio_file(PHOTO)?;
                self.editor.qa_reference_image(&path)?;
                let (plane, ..) = self
                    .editor
                    .qa_reference(CameraView::Front)
                    .ok_or("A vista Frente deveria ter a foto")?;
                ensure(
                    (plane.right.length() * 2. - PHOTO_SIDE).abs() < 1e-3,
                    &format!("A foto deveria ter {PHOTO_SIDE} m de lado: {plane:?}"),
                )
            }
            "est_curve_object_menu" => ensure(
                self.studio_shown("Desenhar curva…") && self.studio_shown("Cubo chanfrado"),
                "+ Objeto deveria oferecer Desenhar curva… no Estúdio",
            ),
            "est_curve_malha_menu" => {
                for text in ["Desenhar curva…", "Shift+C", "Reabrir a última curva"] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O menu Malha deveria mostrar {text}"),
                    )?;
                }
                ensure(
                    self.editor.qa_curve_memory().is_none(),
                    "Ainda não há curva para reabrir",
                )
            }
            "est_curve_started" => {
                let curve = self.curve()?;
                self.curve_undo_kept()?;
                let (_, _, _, from) = curve.frame.ok_or("A vista Frente deveria dar o plano")?;
                let guitar = self.curve_piece(GUITAR)?.id.clone();
                ensure(
                    from == "imagem" && curve.in_view && curve.parent == guitar,
                    &format!("O plano vem da foto, na vista, dentro do Violão: {from}"),
                )?;
                for text in [
                    "Desenhar curva",
                    "Vista Frente · Entra em: Violão",
                    "Plano: no centro da imagem de referência",
                    "Resultado",
                    "Metade espelhada",
                    "Segmentos por trecho",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O cartão deveria mostrar {text}"),
                    )?;
                }
                ensure(
                    self.editor.selected.is_none(),
                    "Nenhuma peça fica selecionada enquanto se desenha",
                )
            }
            "est_curve_mirror" => {
                let curve = self.curve()?;
                ensure(
                    curve.mirror && curve.tab.is_some() && curve.points.is_empty(),
                    "A metade espelhada mostra a linha do meio com a alça",
                )?;
                ensure(
                    self.studio_shown("Linha do meio") && self.studio_shown("Ligada"),
                    "O cartão deveria mostrar a Linha do meio e Metade espelhada ligada",
                )
            }
            "est_curve_half" => {
                // 7 clicks: 12 points mirrored, 36 in the outline; two caps of 36 corners and
                // 36 wall quads.
                let curve = self.curve_counts(7, 36, 38, 72)?;
                ensure(
                    curve.closed && curve.points[0].0.x == 0. && curve.points[6].0.x == 0.,
                    "A metade fecha sozinha, com as pontas na linha do meio",
                )?;
                ensure(
                    curve.crossings == 0 && curve.error.is_none(),
                    &format!("O violão não cruza: {:?}", curve.error),
                )?;
                self.curve_undo_kept()?;
                for text in ["36 pontos no contorno", "Resultado: 38 faces, 72 vértices"] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O cartão deveria dizer {text}"),
                    )?;
                }
                ensure(
                    self.studio_shows("Curva fechada · Placa · 38 faces"),
                    "A linha de status deveria dizer Curva fechada · Placa · 38 faces",
                )?;
                self.curve_before = curve.outline.clone();
                Ok(())
            }
            "est_curve_through_texture" | "est_curve_through_solid" => {
                let name = if label == "est_curve_through_texture" {
                    "curva-metade.png"
                } else {
                    "curva-solido.png"
                };
                let share = self.curve_orange_inside(name)?;
                ensure(
                    share > 0.6,
                    &format!("A foto deveria aparecer dentro do contorno em {name}: {share}"),
                )
            }
            "est_curve_outside" => {
                let curve = self.curve()?;
                ensure(!curve.in_view, "Em perspectiva a curva está fora da vista")?;
                ensure(
                    self.studio_shows("Curva fora da vista")
                        && self.studio_shown("Voltar à vista Frente"),
                    "Fora da vista, o status e o cartão ensinam a voltar",
                )?;
                let share = self.curve_orange_inside("curva-fora-da-vista.png")?;
                ensure(
                    share < 0.25,
                    &format!("Fora da vista o resultado é sólido e cobre a foto: {share}"),
                )
            }
            "est_curve_back" => {
                ensure(
                    self.curve()?.in_view,
                    "O botão do cartão volta à vista Frente",
                )?;
                self.curve_counts(7, 36, 38, 72).map(|_| ())
            }
            "est_curve_camera_mark" => {
                self.camera_before = Some(self.editor.camera.clone());
                Ok(())
            }
            "est_curve_zoomed" => {
                let before = self.camera_before.as_ref().ok_or("Câmera não guardada")?;
                ensure(
                    before.orthographic_size != self.editor.camera.orthographic_size,
                    "A roda deveria aproximar ou afastar enquanto se desenha",
                )?;
                ensure(self.curve()?.in_view, "O zoom não tira da vista")?;
                self.curve_counts(7, 36, 38, 72).map(|_| ())
            }
            "est_curve_selected" => {
                let curve = self.curve()?;
                ensure(
                    curve.selected == Some(3) && !curve.points[3].1,
                    &format!(
                        "O clique na cintura escolhe o ponto 3: {:?}",
                        curve.selected
                    ),
                )?;
                self.curve_before = curve.outline.clone();
                self.curve_counts(7, 36, 38, 72).map(|_| ())
            }
            "est_curve_corner" => {
                let curve = self.curve_counts(7, 36, 38, 72)?;
                ensure(curve.points[3].1, "V deveria fazer da cintura um Canto")?;
                ensure(
                    curve.outline != self.curve_before,
                    "O Canto deveria mudar a linha em volta do ponto",
                )?;
                self.curve_undo_kept()
            }
            "est_curve_undo_inside" => {
                let curve = self.curve_counts(7, 36, 38, 72)?;
                ensure(
                    !curve.points[3].1 && curve.outline == self.curve_before,
                    "Ctrl+Z desfaz só o último passo da curva: a cintura volta a Suave",
                )?;
                self.curve_undo_kept()
            }
            "est_curve_dragged" => {
                let curve = self.curve_counts(7, 36, 38, 72)?;
                let waist = curve.points[3].0;
                ensure(
                    (waist - glam::Vec2::new(0.07, 0.)).length() < 0.003,
                    &format!("A cintura arrastada deveria ir a (0,07, 0): {waist}"),
                )?;
                // The clicked points stay exactly in the line, the mirrored one too.
                let mirrored = glam::Vec2::new(-waist.x, waist.y);
                ensure(
                    curve.outline.iter().any(|p| p.distance(mirrored) < CLOSE),
                    "O outro lado da cintura deveria acompanhar",
                )?;
                self.curve_undo_kept()
            }
            "est_curve_drag_undone" => {
                let points = self.curve_points()?;
                ensure(
                    points[3].distance(glam::Vec2::from(HALF[3])) < CLOSE,
                    &format!("Ctrl+Z põe a cintura de volta: {}", points[3]),
                )?;
                self.curve_counts(7, 36, 38, 72).map(|_| ())
            }
            "est_curve_inserted" => {
                // One more drawn point: 7 spans of 3 in each half.
                let curve = self.curve_counts(8, 42, 44, 84)?;
                // The first click went onto the middle line.
                let drawn: Vec<glam::Vec2> = HALF
                    .iter()
                    .enumerate()
                    .map(|(i, h)| glam::Vec2::new(if i == 0 { 0. } else { h[0] }, h[1]))
                    .collect();
                let between = curve
                    .points
                    .iter()
                    .position(|(p, _)| !drawn.iter().any(|d| p.distance(*d) < CLOSE));
                ensure(
                    between == Some(2),
                    &format!("O ponto entra entre o 1 e o 2: {between:?}"),
                )?;
                self.curve_undo_kept()
            }
            "est_curve_tab" => {
                let curve = self.curve_counts(7, 36, 38, 72)?;
                ensure(
                    (curve.axis_offset - 0.03).abs() < 0.003,
                    &format!("A linha deveria andar 0,03 m: {}", curve.axis_offset),
                )?;
                let points: Vec<_> = curve.points.iter().map(|(p, _)| *p).collect();
                ensure(
                    points[0].x == curve.axis_offset && points[6].x == curve.axis_offset,
                    "As pontas sobre a linha andam com ela",
                )?;
                ensure(
                    (1..6).all(|i| points[i].distance(glam::Vec2::from(HALF[i])) < CLOSE),
                    "Os pontos traçados ficam sobre a foto",
                )
            }
            "est_curve_tab_undone" => {
                let curve = self.curve_counts(7, 36, 38, 72)?;
                ensure(
                    curve.axis_offset == 0. && curve.outline == self.curve_before,
                    "Ctrl+Z devolve a linha ao meio",
                )
            }
            "est_curve_crossing" => {
                let curve = self.curve()?;
                ensure(
                    curve.crossings > 0 && curve.result.is_none(),
                    &format!(
                        "O contorno deveria cruzar e ficar sem resultado: {} {:?}",
                        curve.crossings, curve.error
                    ),
                )?;
                ensure(
                    curve.error.as_deref() == Some(CROSSING) && self.studio_shown(CROSSING),
                    &format!("O cartão deveria dizer: {CROSSING}"),
                )
            }
            "est_curve_crossing_kept" => {
                let curve = self.curve()?;
                ensure(
                    curve.crossings > 0 && self.editor.curve_active(),
                    "Enter não aplica um contorno que cruza",
                )?;
                self.curve_undo_kept()
            }
            "est_curve_applied" => {
                ensure(!self.editor.curve_active(), "Aplicar fecha a ferramenta")?;
                let (undo, pending, label) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark + 1
                        && !pending
                        && label.as_deref() == Some("Desenhar curva"),
                    &format!("Um passo Desenhar curva no desfazer: {undo} {label:?}"),
                )?;
                let guitar = self.curve_piece(GUITAR)?.id.clone();
                let plate = self.curve_piece("Placa")?;
                ensure(
                    plate.parent.as_deref() == Some(guitar.as_str())
                        && self.editor.selected.as_deref() == Some(plate.id.as_str()),
                    "A Placa entra no Violão e fica selecionada",
                )?;
                let mesh = plate.mesh.as_ref().ok_or("A Placa deveria ser uma malha")?;
                ensure(
                    counts(mesh) == (38, 72) && boundary_edges(mesh) == 0,
                    &format!(
                        "A Placa: 38 faces, 72 vértices, fechada; tem {:?} e {} bordas",
                        counts(mesh),
                        boundary_edges(mesh)
                    ),
                )?;
                let (min, max) = mesh.prepared().bounds.ok_or("Placa vazia")?;
                ensure(
                    ((max - min).z - 0.08).abs() < 1e-4,
                    &format!("A espessura digitada é 0,08 m: {}", (max - min).z),
                )
            }
            "est_curve_undone" => {
                let (undo, ..) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark && self.curve_piece("Placa").is_err(),
                    "Um Ctrl+Z tira a Placa",
                )
            }
            "est_curve_redone" => {
                let (undo, ..) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark + 1 && self.curve_piece("Placa").is_ok(),
                    "Ctrl+Y traz a Placa de volta",
                )
            }
            "est_curve_reopened" => {
                let curve = self.curve_counts(7, 36, 38, 72)?;
                ensure(
                    curve.mirror && curve.closed && curve.in_view,
                    "Reabrir traz o violão como foi aplicado",
                )?;
                self.curve_undo_kept()
            }
            "est_curve_rings" => {
                // Two rings: inner points on both caps.
                let curve = self.curve_counts(7, 36, 182, 216)?;
                ensure(curve.fill_rings, "Preenchimento Anéis")?;
                ensure(
                    self.studio_shown("Resultado: 182 faces, 216 vértices"),
                    "O cartão deveria contar os anéis",
                )
            }
            "est_curve_cancelled" => {
                let (undo, pending, _) = self.editor.qa_history();
                ensure(
                    !self.editor.curve_active() && !pending && undo == self.undo_mark,
                    &format!(
                        "Esc deixa o desfazer como estava: {undo} (marca {}), pendente {pending}",
                        self.undo_mark
                    ),
                )?;
                ensure(
                    self.editor.scene().entities.len() == self.initial_entities,
                    "Esc não deixa peça nova",
                )?;
                ensure(
                    self.editor.qa_curve_memory().is_some(),
                    "A curva cancelada fica para Reabrir a última curva",
                )
            }
            "est_curve_lathe" => {
                // 4 spans of 3: 13 samples, one pole on the axis. V = 8·12 + 1, F = 8·12.
                let curve = self.curve_counts(5, 13, 96, 97)?;
                ensure(
                    curve.lathe && curve.points[1].1 && curve.points[0].0.x == 0.,
                    "Torno, o segundo ponto Canto e o primeiro no eixo",
                )?;
                let mesh = curve.result.as_ref().unwrap();
                ensure(
                    boundary_edges(mesh) == 8,
                    &format!("A boca aberta tem 8 arestas: {}", boundary_edges(mesh)),
                )?;
                ensure(
                    self.studio_shown("13 pontos no perfil")
                        && self.studio_shown("Resultado: 96 faces, 97 vértices"),
                    "O cartão deveria contar o perfil e o resultado",
                )?;
                self.curve_undo_kept()
            }
            "est_curve_lathe_applied" => {
                ensure(!self.editor.curve_active(), "Enter aplica o Torno")?;
                let (undo, ..) = self.editor.qa_history();
                ensure(undo == self.undo_mark + 1, "Um passo no desfazer")?;
                let guitar = self.curve_piece(GUITAR)?.id.clone();
                let piece = self.curve_piece("Torneado")?;
                let mesh = piece
                    .mesh
                    .as_ref()
                    .ok_or("O Torneado deveria ser uma malha")?;
                ensure(
                    piece.parent.as_deref() == Some(guitar.as_str())
                        && counts(mesh) == (96, 97)
                        && boundary_edges(mesh) == 8,
                    "O Torneado entra no Violão com 96 faces, 97 vértices e 8 arestas de borda",
                )
            }
            "est_curve_silhouette" => {
                let curve = self.curve()?;
                ensure(
                    curve.lathe && curve.closed && curve.halves == [true, true] && curve.across > 0,
                    &format!(
                        "A silhueta fechada passa do eixo, com as duas metades: {:?} {}",
                        curve.halves, curve.across
                    ),
                )?;
                // Red marks the half the first offer, "Usar a metade da direita", leaves out.
                ensure(
                    curve.across_at.iter().all(|p| p.x < curve.axis_offset),
                    &format!(
                        "O vermelho deveria ficar à esquerda do eixo ({}): {:?}",
                        curve.axis_offset, curve.across_at
                    ),
                )?;
                for text in [
                    "O perfil fechado passa dos dois lados do eixo.",
                    "Usar a metade da direita",
                    "Usar a da esquerda",
                ] {
                    ensure(
                        self.studio_shown(text),
                        &format!("O cartão deveria mostrar {text}"),
                    )?;
                }
                // The two offers side by side on one row.
                let rect = |text: &str| {
                    self.surface
                        .texts
                        .iter()
                        .find(|t| t.text == text)
                        .map(|t| t.rect)
                };
                let (right, left) = (
                    rect("Usar a metade da direita").ok_or("Botão da direita ausente")?,
                    rect("Usar a da esquerda").ok_or("Botão da esquerda ausente")?,
                );
                ensure(
                    (right.center().y - left.center().y).abs() < 2. && left.left() > right.right(),
                    "As duas metades deveriam ficar lado a lado, numa linha",
                )?;
                self.studio_panel_fits()
            }
            "est_curve_half_used" => {
                let curve = self.curve()?;
                ensure(
                    !curve.closed && curve.ended && curve.result.is_some(),
                    &format!(
                        "A metade da direita vira um perfil aberto: {:?}",
                        curve.error
                    ),
                )?;
                ensure(
                    curve.points.iter().all(|(p, _)| p.x >= 0.)
                        && curve.points.first().unwrap().0.x == 0.
                        && curve.points.last().unwrap().0.x == 0.,
                    "O perfil fica do lado direito, com as pontas no eixo",
                )
            }
            "est_curve_loose_card" => {
                let curve = self.curve()?;
                ensure(
                    curve.loose && curve.result.is_some(),
                    "Destino Solta, com resultado",
                )?;
                // The Violão is at the root of the scene: the piece goes there, on its own.
                ensure(
                    self.studio_shows("Fica solta na cena"),
                    "O cartão deveria dizer: Fica solta na cena",
                )
            }
            "est_curve_loose_applied" => {
                ensure(!self.editor.curve_active(), "Aplicar fecha a ferramenta")?;
                let (undo, pending, label) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark + 1
                        && !pending
                        && label.as_deref() == Some("Desenhar curva"),
                    &format!("Um passo Desenhar curva no desfazer: {undo} {label:?}"),
                )?;
                let id = self
                    .editor
                    .selected
                    .clone()
                    .ok_or("A peça solta deveria ficar selecionada")?;
                let piece = self
                    .editor
                    .scene()
                    .entity(&id)
                    .ok_or("A peça solta deveria existir")?;
                ensure(
                    piece.name == "Torneado" && piece.parent.is_none() && piece.mesh.is_some(),
                    &format!(
                        "Um Torneado solto na raiz da cena: {} sob {:?}",
                        piece.name, piece.parent
                    ),
                )?;
                ensure(
                    self.editor.studio.focus.as_deref() == Some(id.as_str()),
                    "O Estúdio passa a mostrar a peça solta",
                )?;
                ensure(
                    self.editor.scene().entities.len() == self.initial_entities + 1,
                    "Uma peça nova, nenhuma outra mexida",
                )
            }
            "est_curve_loose_undone" => {
                let guitar = self.curve_piece(GUITAR)?.id.clone();
                let (undo, ..) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark
                        && self.editor.scene().entities.len() == self.initial_entities,
                    "Um Ctrl+Z tira a peça solta",
                )?;
                ensure(
                    self.editor.studio.focus.as_deref() == Some(guitar.as_str()),
                    &format!(
                        "Depois do Ctrl+Z, o Estúdio volta ao Violão: {:?}",
                        self.editor.studio.focus
                    ),
                )
            }
            "est_curve_loose_redone" => {
                let (undo, ..) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark + 1
                        && self.editor.scene().entities.len() == self.initial_entities + 1,
                    "Ctrl+Y traz a peça solta de volta",
                )?;
                self.curve_loose_shown(1)
            }
            "est_curve_loose_chain" => {
                let (undo, ..) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark + 2,
                    &format!("Dois passos Desenhar curva: {undo}"),
                )?;
                self.curve_loose_shown(2)
            }
            "est_curve_loose_chain_undone" => {
                let (undo, ..) = self.editor.qa_history();
                ensure(
                    undo == self.undo_mark + 1,
                    &format!("Um Ctrl+Z tira a segunda peça solta: {undo}"),
                )?;
                let focus = self
                    .editor
                    .studio
                    .focus
                    .clone()
                    .ok_or("O Estúdio deveria mostrar a primeira peça solta")?;
                let piece = self
                    .editor
                    .scene()
                    .entity(&focus)
                    .ok_or("A primeira peça solta deveria existir")?;
                ensure(
                    piece.name == "Torneado"
                        && piece.parent.is_none()
                        && self.editor.scene().entities.len() == self.initial_entities + 1,
                    &format!(
                        "Depois do Ctrl+Z, o Estúdio volta à primeira peça solta, não a {}",
                        piece.name
                    ),
                )
            }
            "est_curve_reopened_profile" => {
                let curve = self.curve()?;
                let kept = self.editor.qa_curve_memory();
                ensure(
                    curve.lathe && Some(curve.points.len()) == kept && curve.ended,
                    "Reabrir traz o último perfil",
                )?;
                self.curve_undo_kept()
            }
            _ => Err(format!("Verificação desconhecida: {label}")),
        }
    }
}

#[test]
#[ignore = "Native WGPU window: Desenhar curva over a reference photo, Placa, Anéis and Torno"]
#[cfg(target_os = "windows")]
fn native_estudio_curves_workflow() {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let output = oxy_core::qa::output_dir("estudio/curvas");
    std::fs::create_dir_all(&output).unwrap();
    let root = std::env::temp_dir().join(format!("oxy-estudio-curvas-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("project.oxy.json");
    let mut project =
        oxy_core::editing::blank_project("Estúdio: curvas", SceneKind::ThreeD).unwrap();
    let guitar = Entity::new(GUITAR, None);
    let mut neck = Entity::new("Braço", Some(Primitive::Cube));
    neck.parent = Some(guitar.id.clone());
    neck.transform.position = [0., 0.45, 0.];
    neck.transform.scale = [0.05, 0.2, 0.05];
    let mut mark = Entity::new("Base", Some(Primitive::Cube));
    mark.parent = Some(guitar.id.clone());
    mark.transform.position = [0., -0.4, 0.];
    mark.transform.scale = [0.05; 3];
    project.scenes[0].entities.extend([guitar, neck, mark]);
    oxy_core::persistence::save_project(&path, &project).unwrap();
    photo().save(&root.join(PHOTO)).unwrap();
    // The photo too, beside the captures, to look at with them.
    photo().save(&output.join(PHOTO)).unwrap();
    let report = Arc::new(Mutex::new(Report::default()));
    let shared = report.clone();
    let artifacts = output.clone();
    eframe::run_native(
        "OXY Engine — QA Estúdio: curvas",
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
            let none = Modifiers::NONE;
            let click = |at: [f32; 2]| [Action::PlaneClick(at, none, false), Action::Wait(4)];
            let undo = [Action::Key(Key::Z, true), Action::Wait(4)];
            let shift_c = [Action::Chord(Key::C, Modifiers::SHIFT), Action::Wait(4)];
            let view_menu = [Action::Click("Visualização"), Action::Wait(3)];
            let mut actions = vec![
                // The notice of the old layout would keep the toasts out of sight.
                Action::Click("Dispensar"),
                Action::Wait(3),
                // Nothing open in the Studio: Shift+C says what to do.
                Action::Click("Estúdio"),
                Action::Wait(4),
                Action::Chord(Key::C, Modifiers::SHIFT),
                Action::Wait(4),
                Action::Check("est_curve_no_piece"),
                Action::Click("Dispensar"),
                Action::Wait(3),
                Action::Click("Cena"),
                Action::Wait(3),
                Action::SelectEntity(GUITAR),
                Action::Click("Estúdio"),
                Action::Wait(4),
                Action::Chord(Key::Num1, Modifiers::ALT),
                Action::Wait(4),
                Action::Check("est_curve_photo"),
                Action::Wait(4),
                // Both menus offer the tool.
                Action::Click("+ Objeto"),
                Action::Wait(4),
                Action::Check("est_curve_object_menu"),
                Action::Screenshot("menu-objeto.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                Action::Click("Malha"),
                Action::Wait(4),
                Action::Check("est_curve_malha_menu"),
                Action::Screenshot("menu-malha.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(3),
                // The guitar: Metade espelhada and seven clicks down the right half.
                Action::Check("est_curve_mark"),
            ];
            actions.extend(shift_c.clone());
            actions.extend([
                Action::Check("est_curve_started"),
                Action::ClickControl("Metade espelhada"),
                Action::Wait(4),
                Action::Check("est_curve_mirror"),
            ]);
            for at in HALF {
                actions.extend(click(at));
            }
            actions.extend([
                Action::Wait(3),
                Action::Check("est_curve_half"),
                Action::Screenshot("curva-metade.png"),
                Action::Check("est_curve_through_texture"),
            ]);
            // Sólido: still see-through over the photo in the view.
            actions.extend(view_menu.clone());
            // A choice in the menu closes it.
            actions.extend([Action::ClickControl("Sólido"), Action::Wait(3)]);
            actions.extend([
                Action::Screenshot("curva-solido.png"),
                Action::Check("est_curve_through_solid"),
                // Out of the view, in perspective, the result is solid.
                Action::Chord(Key::Num0, Modifiers::ALT),
                Action::Wait(5),
                Action::Screenshot("curva-fora-da-vista.png"),
                Action::Check("est_curve_outside"),
                Action::Click("Voltar à vista Frente"),
                Action::Wait(5),
                Action::Check("est_curve_back"),
            ]);
            actions.extend(view_menu);
            actions.extend([Action::ClickControl("Textura"), Action::Wait(3)]);
            actions.extend([
                // The wheel zooms while drawing.
                Action::Check("est_curve_camera_mark"),
                Action::WheelZoom(-40.),
                Action::Wait(5),
                Action::Check("est_curve_zoomed"),
                // V makes the waist a Canto; Ctrl+Z inside the tool undoes only that.
                Action::PlaneClick(HALF[3], none, false),
                Action::Wait(4),
                Action::Check("est_curve_selected"),
                Action::Key(Key::V, false),
                Action::Wait(4),
                Action::Check("est_curve_corner"),
                Action::Screenshot("canto.png"),
            ]);
            actions.extend(undo.clone());
            actions.extend([
                Action::Check("est_curve_undo_inside"),
                // A point dragged, its mirror following; Ctrl+Z puts it back.
                Action::PlaneDrag(HALF[3], [0.07, 0.]),
                Action::Wait(4),
                Action::Check("est_curve_dragged"),
                Action::Screenshot("ponto-arrastado.png"),
            ]);
            actions.extend(undo.clone());
            actions.extend([
                Action::Check("est_curve_drag_undone"),
                // Shift+click on the line puts a point in it.
                Action::LineClick(4, Modifiers::SHIFT),
                Action::Wait(4),
                Action::Check("est_curve_inserted"),
            ]);
            actions.extend(undo.clone());
            actions.extend([
                Action::Check("est_curve_half"),
                // The tab moves the middle line, and the half's ends on it.
                Action::TabDrag(0.03),
                Action::Wait(4),
                Action::Check("est_curve_tab"),
                Action::Screenshot("alca-da-linha.png"),
            ]);
            actions.extend(undo.clone());
            actions.extend([
                Action::Check("est_curve_tab_undone"),
                // A crossing: red, and Enter applies nothing.
                Action::PlaneDrag(HALF[5], [0.17, 0.05]),
                Action::Wait(4),
                Action::Check("est_curve_crossing"),
                Action::Screenshot("cruzamento.png"),
                Action::Key(Key::Enter, false),
                Action::Wait(4),
                Action::Check("est_curve_crossing_kept"),
                // Enter said why in a warning; it would stay over the next captures.
                Action::Click("Dispensar"),
                Action::Wait(3),
            ]);
            actions.extend(undo.clone());
            actions.extend([
                Action::Check("est_curve_half"),
                Action::Screenshot("cartao-placa.png"),
                // The thickness typed, Enter applies: a Placa inside the Violão, one step.
                Action::EditValue("Espessura", "0,08"),
                Action::Wait(5),
                Action::Check("est_curve_applied"),
                Action::Chord(Key::Num0, Modifiers::ALT),
                Action::Wait(5),
                Action::Screenshot("placa.png"),
                Action::Chord(Key::Num0, Modifiers::ALT),
                Action::Wait(4),
            ]);
            actions.extend(undo.clone());
            actions.extend([
                Action::Check("est_curve_undone"),
                Action::Chord(Key::Y, ctrl),
                Action::Wait(4),
                Action::Check("est_curve_redone"),
                // Reabrir a última curva, with Anéis; Esc leaves the undo as it was.
                Action::Check("est_curve_mark"),
                Action::Click("Malha"),
                Action::Wait(4),
                Action::Click("Reabrir a última curva"),
                Action::Wait(5),
                Action::Check("est_curve_reopened"),
                Action::ClickControl("Anéis"),
                Action::Wait(4),
                Action::Check("est_curve_rings"),
                Action::Screenshot("aneis.png"),
                Action::Key(Key::Escape, false),
                Action::Wait(4),
                Action::Check("est_curve_cancelled"),
                // The vase: Torno, five clicks from the axis up, the second a Canto.
                Action::Check("est_curve_mark"),
            ]);
            actions.extend(shift_c.clone());
            actions.extend([Action::ClickControl("Torno"), Action::Wait(4)]);
            for at in VASE {
                actions.extend(click(at));
            }
            actions.extend([
                Action::WaitSeconds(0.4),
                Action::PlaneClick(VASE[1], none, false),
                Action::Wait(4),
                Action::Key(Key::V, false),
                Action::Wait(4),
                Action::Check("est_curve_lathe"),
                Action::Screenshot("cartao-torno.png"),
                Action::Key(Key::Enter, false),
                Action::Wait(5),
                Action::Check("est_curve_lathe_applied"),
                Action::Chord(Key::Num0, Modifiers::ALT),
                Action::Wait(5),
                Action::Screenshot("torno.png"),
                Action::Chord(Key::Num0, Modifiers::ALT),
                Action::Wait(4),
                // A closed silhouette across the axis: the card offers a half.
                Action::Check("est_curve_mark"),
            ]);
            actions.extend(shift_c);
            actions.extend([Action::ClickControl("Torno"), Action::Wait(4)]);
            for at in SILHOUETTE {
                actions.extend(click(at));
            }
            actions.extend([
                Action::WaitSeconds(0.4),
                Action::PlaneClick(SILHOUETTE[0], none, false),
                Action::Wait(5),
                Action::Check("est_curve_silhouette"),
                Action::Screenshot("silhueta.png"),
                Action::Click("Usar a metade da direita"),
                Action::Wait(5),
                Action::Check("est_curve_half_used"),
                Action::Key(Key::Escape, false),
                Action::Wait(4),
                Action::Check("est_curve_cancelled"),
                Action::Click("Malha"),
                Action::Wait(4),
                Action::Click("Reabrir a última curva"),
                Action::Wait(5),
                Action::Check("est_curve_reopened_profile"),
                Action::Key(Key::Escape, false),
                Action::Wait(4),
                Action::Check("est_curve_cancelled"),
                // The profile again, applied Solta: beside the Violão, at the root of the scene.
                Action::Check("est_curve_mark"),
                Action::Click("Malha"),
                Action::Wait(4),
                Action::Click("Reabrir a última curva"),
                Action::Wait(5),
                Action::ClickControl("Solta"),
                Action::Wait(4),
                Action::Check("est_curve_loose_card"),
                Action::Screenshot("solta.png"),
                Action::Key(Key::Enter, false),
                Action::Wait(6),
                Action::Check("est_curve_loose_applied"),
                Action::Screenshot("solta-aplicada.png"),
            ]);
            actions.extend(undo.clone());
            actions.extend([
                Action::Wait(4),
                Action::Check("est_curve_loose_undone"),
                Action::Chord(Key::Y, ctrl),
                Action::Wait(5),
                Action::Check("est_curve_loose_redone"),
                // A second loose piece drawn from the first, then both undone.
                Action::Click("Malha"),
                Action::Wait(4),
                Action::Click("Reabrir a última curva"),
                Action::Wait(5),
                Action::Check("est_curve_loose_card"),
                Action::Key(Key::Enter, false),
                Action::Wait(6),
                Action::Check("est_curve_loose_chain"),
            ]);
            actions.extend(undo.clone());
            actions.extend([
                Action::Wait(4),
                Action::Check("est_curve_loose_chain_undone"),
            ]);
            actions.extend(undo.clone());
            actions.extend([Action::Wait(4), Action::Check("est_curve_loose_undone")]);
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
    std::fs::write(output.join("native-estudio-curvas.txt"), &text).unwrap();
    assert!(r.done && r.error.is_none(), "{text}");
}
