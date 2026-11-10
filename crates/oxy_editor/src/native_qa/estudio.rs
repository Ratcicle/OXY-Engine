//! The Studio without its old blocks: a vertex moves, the brush erases and keeps its strength,
//! the collider stays out of the way, the timeline answers to the keyboard and the piece can be
//! seen from each side with no perspective.
use super::*;
use crate::app::StudioBackdrop;
use oxy_core::{
    animation::Clip,
    document::*,
    geometry::{self, selection::Mode},
    painting::PaintImage,
};
use oxy_render::CameraView;

const TRANSLUCENT: [u8; 4] = [255, 0, 0, 128];
const TEXTURE_BASE: [u8; 4] = [235, 231, 218, 255];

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
    pub(super) fn check_studio(&mut self, label: &str) -> Result<(), String> {
        let collider_shown = self
            .surface
            .texts
            .iter()
            .any(|t| t.text.contains("Colisor sólido"));
        match label {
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
            _ => Err(format!("Check desconhecido: {label}")),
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
