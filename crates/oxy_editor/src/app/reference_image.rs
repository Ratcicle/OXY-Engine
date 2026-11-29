//! Reference images of the Studio: one picture for each ready-made view, shown behind the
//! piece while the camera is exactly in that view. They belong to the editor session: never to
//! the project, the game or the export, and closing the editor forgets them.
use super::*;
use oxy_render::{CameraView, ReferencePlane};
use std::collections::HashMap;

/// How strongly a picture shows when it is chosen, in per cent, and what the slider allows.
pub(crate) const OPACITY_DEFAULT: u8 = 60;
pub(crate) const OPACITY_RANGE: std::ops::RangeInclusive<u8> = 10..=100;
pub(crate) const OPACITY_STEP: f64 = 5.;
/// How much larger than the piece the picture is put, by the larger side of each.
const AROUND_PIECE: f32 = 1.2;
/// Larger side of the picture kept for the menu, in pixels: twice the square it is drawn in.
const THUMBNAIL: u32 = 68;

pub(crate) struct ReferenceImage {
    /// The file's name, as the menu shows it.
    pub(crate) name: String,
    pub(crate) visible: bool,
    /// In per cent.
    pub(crate) opacity: u8,
    /// Where it was put when it was chosen. It names the renderer's upload of the picture.
    plane: ReferencePlane,
    /// None in tests that never draw the menu.
    thumbnail: Option<egui::TextureHandle>,
}

impl ReferenceImage {
    /// The middle of the picture, in the world: a curve drawn over it lies on it.
    pub(crate) fn center(&self) -> Vec3 {
        self.plane.center
    }
    /// The picture as the view draws it now.
    fn shown(&self) -> ReferencePlane {
        ReferencePlane {
            opacity: f32::from(self.opacity) / 100.,
            ..self.plane
        }
    }

    /// The picture in the square of the menu's row, whole and in its proportions.
    pub(crate) fn draw_thumbnail(&self, ui: &mut egui::Ui, side: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        ui.painter().rect_filled(rect, 4., crate::theme::BG_BASE);
        if let Some(texture) = &self.thumbnail {
            let size = texture.size_vec2();
            let fitted = size * (side / size.max_elem().max(1.));
            egui::Image::from_texture(texture)
                .corner_radius(4)
                .paint_at(ui, Rect::from_center_size(rect.center(), fitted));
        }
    }
}

/// The pictures of the session, by the view each belongs to.
#[derive(Default)]
pub(crate) struct ReferenceImages {
    views: HashMap<CameraView, ReferenceImage>,
    /// Names the next upload: a picture that takes the place of another never shares its name.
    next: u64,
}

impl ReferenceImages {
    pub(crate) fn get(&self, view: CameraView) -> Option<&ReferenceImage> {
        self.views.get(&view)
    }

    pub(crate) fn get_mut(&mut self, view: CameraView) -> Option<&mut ReferenceImage> {
        self.views.get_mut(&view)
    }

    /// The picture this frame's view shows: the one of the ready-made view the camera is
    /// exactly in, in either projection, while it is marked to show. Only in the Studio's 3D
    /// view (`studio_3d`): the Scene, the game and the previews never see one.
    pub(crate) fn shown(&self, studio_3d: bool, camera: &CameraState) -> Option<ReferencePlane> {
        if !studio_3d {
            return None;
        }
        self.views
            .get(&camera.current_view()?)
            .filter(|reference| reference.visible)
            .map(ReferenceImage::shown)
    }

    /// Puts `picture` on `view` and answers the upload of the one it takes the place of. A new
    /// picture shows; one that replaces another keeps the strength the person had set.
    fn put(
        &mut self,
        view: CameraView,
        name: String,
        plane: ReferencePlane,
        thumbnail: Option<egui::TextureHandle>,
    ) -> Option<u64> {
        let opacity = self.get(view).map_or(OPACITY_DEFAULT, |old| old.opacity);
        self.views
            .insert(
                view,
                ReferenceImage {
                    name,
                    visible: true,
                    opacity,
                    plane,
                    thumbnail,
                },
            )
            .map(|old| old.plane.image)
    }

    fn remove(&mut self, view: CameraView) -> Option<u64> {
        self.views.remove(&view).map(|old| old.plane.image)
    }
}

/// Where a picture of `size` pixels goes when it is chosen for `view`: around the middle of
/// `bounds`, the box of the piece in the Studio, and [`AROUND_PIECE`] times its larger side as
/// that view sees it, in the picture's own proportions. With no piece to measure against, in
/// the middle of what the camera looks at and over a little more than half its height.
fn placement(
    image: u64,
    size: [u32; 2],
    view: CameraView,
    bounds: Option<(Vec3, Vec3)>,
    camera: &CameraState,
) -> ReferencePlane {
    let seen = bounds
        .filter(|(min, max)| min.is_finite() && max.is_finite())
        .map(|(min, max)| ((min + max) * 0.5, oxy_render::seen_side(view, min, max)))
        .filter(|(_, side)| *side > 1e-4);
    let (center, side) = seen.unwrap_or((camera.target, camera.orthographic_half_height()));
    ReferencePlane::facing(image, size, view, center, side * AROUND_PIECE, 1.)
}

/// `picture` small enough for the menu, whole and in its proportions.
fn thumbnail(picture: &PaintImage) -> egui::ColorImage {
    let larger = picture.width.max(picture.height).max(1);
    let scaled = |side: u32| (side * THUMBNAIL.min(larger)).div_ceil(larger).max(1);
    let (width, height) = (scaled(picture.width), scaled(picture.height));
    let small = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
        picture.width,
        picture.height,
        picture.pixels.as_slice(),
    )
    .map(|source| image::imageops::thumbnail(&source, width, height).into_raw())
    .unwrap_or_else(|| vec![0; (width * height * 4) as usize]);
    egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &small)
}

impl Editor {
    /// The box, in the world, of what the Studio shows: the piece in it and its children.
    pub(super) fn studio_piece_bounds(&self) -> Option<(Vec3, Vec3)> {
        let focus = self.studio.focus.clone()?;
        let bounds = oxy_render::offscreen::framed_bounds(self.scene(), &[focus]).ok()?;
        Some((bounds.min, bounds.max))
    }

    /// The reference picture of this frame's render, set only around it as the backdrop is.
    pub(super) fn studio_reference(&self) -> Option<ReferencePlane> {
        self.view.references.shown(self.studio_3d(), &self.camera)
    }

    /// Asks for a PNG, as importing an image does, and puts it on `view`.
    pub(super) fn choose_reference_image(&mut self, view: CameraView) {
        self.pause();
        let Some(path) = rfd::FileDialog::new()
            .set_title("Escolher imagem de referência")
            .add_filter("Imagem PNG", &["png"])
            .pick_file()
        else {
            return;
        };
        self.place_reference_image(view, &path);
    }

    /// Puts the PNG at `path` on `view`, or says why not and leaves the view as it was.
    fn place_reference_image(&mut self, view: CameraView, path: &Path) {
        if let Err(error) = self.load_reference_image(view, path) {
            self.log(format!("Imagem de referência: {error}"));
            self.notice_last(false);
        }
    }

    fn load_reference_image(&mut self, view: CameraView, path: &Path) -> Result<(), String> {
        // Read and checked as an imported image is: a PNG, within the same sizes.
        let picture = PaintImage::load(path)?;
        let image = self.view.references.next;
        self.renderer.set_reference_image(
            &self.render_state,
            image,
            picture.width,
            picture.height,
            &picture.pixels,
        )?;
        self.view.references.next += 1;
        let plane = placement(
            image,
            [picture.width, picture.height],
            view,
            self.studio_piece_bounds(),
            &self.camera,
        );
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let small = self.context.load_texture(
            "Miniatura da imagem de referência",
            thumbnail(&picture),
            egui::TextureOptions::LINEAR,
        );
        if let Some(old) = self.view.references.put(view, name, plane, Some(small)) {
            self.renderer.forget_reference_image(old);
        }
        Ok(())
    }

    pub(super) fn remove_reference_image(&mut self, view: CameraView) {
        if let Some(old) = self.view.references.remove(view) {
            self.renderer.forget_reference_image(old);
        }
    }

    /// The file dialog's part of choosing a picture, for the view the camera is in.
    #[cfg(test)]
    pub(crate) fn qa_reference_image(&mut self, path: &Path) -> Result<(), String> {
        let view = self
            .camera
            .current_view()
            .ok_or("A câmera não está numa vista pronta")?;
        self.place_reference_image(view, path);
        Ok(())
    }

    /// Where the picture of `view` stands and how it shows: its centre, the vectors to its
    /// right side and to its top, its strength in per cent and whether it is marked to show.
    #[cfg(test)]
    pub(crate) fn qa_reference(&self, view: CameraView) -> Option<(ReferencePlane, u8, bool)> {
        let reference = self.view.references.get(view)?;
        Some((reference.plane, reference.opacity, reference.visible))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [u32; 2] = [330, 520];

    fn camera() -> CameraState {
        CameraState::for_scene(&Scene::new("Referência", SceneKind::ThreeD))
    }
    fn plane(image: u64, view: CameraView) -> ReferencePlane {
        ReferencePlane::facing(image, SIZE, view, Vec3::ZERO, 2., 1.)
    }

    #[test]
    fn a_picture_goes_around_the_piece_a_fifth_larger_than_its_larger_side() {
        let bounds = (Vec3::new(1., 0., -3.), Vec3::new(3., 1., 1.));
        let camera = camera();
        // From the front the piece is 2 wide and 1 tall; from the side, 4 wide.
        for (view, side) in [
            (CameraView::Front, 2.),
            (CameraView::Right, 4.),
            (CameraView::Top, 4.),
        ] {
            let placed = placement(5, SIZE, view, Some(bounds), &camera);
            assert_eq!(placed.image, 5);
            assert_eq!(placed.center, Vec3::new(2., 0.5, -1.), "{view:?}");
            // The picture is taller than wide: its height is the larger side.
            let (width, height) = (placed.right.length() * 2., placed.up.length() * 2.);
            assert!((height - side * 1.2).abs() < 1e-5, "{view:?}: {height}");
            assert!(
                (width / height - 330. / 520.).abs() < 1e-5,
                "{view:?}: {width}"
            );
            assert_eq!(placed.opacity, 1.);
            let [right, up] = view.screen_axes();
            assert!(placed.right.normalize().abs_diff_eq(right, 1e-6));
            assert!(placed.up.normalize().abs_diff_eq(up, 1e-6));
        }
        // A wide picture measures by its width.
        let wide = placement(5, [400, 100], CameraView::Front, Some(bounds), &camera);
        assert!((wide.right.length() * 2. - 2.4).abs() < 1e-5);
        assert!((wide.up.length() * 2. - 0.6).abs() < 1e-5);
    }

    #[test]
    fn with_no_piece_to_measure_a_picture_takes_the_middle_of_the_view() {
        let mut camera = camera();
        camera.target = Vec3::new(4., 2., -1.);
        let half = camera.orthographic_half_height();
        let flat = (Vec3::splat(1.), Vec3::splat(1.));
        let endless = (Vec3::splat(f32::NEG_INFINITY), Vec3::splat(f32::INFINITY));
        for bounds in [None, Some(flat), Some(endless)] {
            let placed = placement(1, [100, 100], CameraView::Front, bounds, &camera);
            assert_eq!(placed.center, camera.target);
            assert!((placed.up.length() * 2. - half * 1.2).abs() < 1e-5);
            assert!(placed.right.is_finite() && placed.up.is_finite());
        }
    }

    #[test]
    fn a_picture_shows_only_in_its_own_view_of_the_studio() {
        let mut references = ReferenceImages::default();
        assert_eq!(
            references.put(
                CameraView::Front,
                "frente.png".into(),
                plane(0, CameraView::Front),
                None
            ),
            None
        );
        let mut camera = camera();
        assert_eq!(references.shown(true, &camera), None, "a free view");
        camera.apply_view(CameraView::Front);
        let shown = references.shown(true, &camera).unwrap();
        assert_eq!(shown.image, 0);
        assert_eq!(shown.opacity, 0.6);
        // The view is the angles: the projection does not take part.
        camera.orthographic = false;
        assert_eq!(references.shown(true, &camera), Some(shown));
        // Panning and zooming keep the view, and the picture stays where it was put.
        camera.pan([40., -25.], [800, 600]);
        camera.zoom(120.);
        assert_eq!(references.shown(true, &camera), Some(shown));
        // Outside the Studio's 3D view nothing shows, whatever the camera.
        assert_eq!(references.shown(false, &camera), None);
        for view in CameraView::ALL {
            camera.apply_view(view);
            assert_eq!(
                references.shown(true, &camera).is_some(),
                view == CameraView::Front,
                "{view:?}"
            );
        }
        camera.apply_view(CameraView::Front);
        camera.orbit([1., 0.]);
        assert_eq!(references.shown(true, &camera), None, "one pixel of orbit");
    }

    #[test]
    fn mostrar_opacity_and_remover_act_on_the_picture_of_one_view() {
        let mut references = ReferenceImages::default();
        references.put(
            CameraView::Front,
            "frente.png".into(),
            plane(0, CameraView::Front),
            None,
        );
        references.put(
            CameraView::Top,
            "topo.png".into(),
            plane(1, CameraView::Top),
            None,
        );
        let mut camera = camera();
        camera.apply_view(CameraView::Front);
        let front = references.get_mut(CameraView::Front).unwrap();
        assert!(front.visible && front.opacity == OPACITY_DEFAULT);
        front.opacity = 35;
        assert_eq!(references.shown(true, &camera).unwrap().opacity, 0.35);
        references.get_mut(CameraView::Front).unwrap().visible = false;
        assert_eq!(references.shown(true, &camera), None);
        camera.apply_view(CameraView::Top);
        let top = references.shown(true, &camera).unwrap();
        assert_eq!((top.image, top.opacity), (1, 0.6));
        // Removing answers the upload to drop, once.
        assert_eq!(references.remove(CameraView::Top), Some(1));
        assert_eq!(references.remove(CameraView::Top), None);
        assert_eq!(references.shown(true, &camera), None);
        assert!(references.get(CameraView::Front).is_some());
    }

    #[test]
    fn another_picture_takes_the_place_and_keeps_the_strength() {
        let mut references = ReferenceImages::default();
        references.put(
            CameraView::Left,
            "a.png".into(),
            plane(0, CameraView::Left),
            None,
        );
        let first = references.get_mut(CameraView::Left).unwrap();
        first.opacity = 85;
        first.visible = false;
        let old = references.put(
            CameraView::Left,
            "b.png".into(),
            plane(1, CameraView::Left),
            None,
        );
        assert_eq!(old, Some(0), "the upload to drop");
        let second = references.get(CameraView::Left).unwrap();
        assert_eq!(second.name, "b.png");
        assert_eq!((second.opacity, second.visible), (85, true));
    }

    #[test]
    fn the_opacity_slider_goes_from_ten_to_a_hundred_in_fives() {
        assert_eq!(OPACITY_RANGE, 10..=100);
        assert_eq!(OPACITY_STEP, 5.);
        assert!(OPACITY_RANGE.contains(&OPACITY_DEFAULT));
        assert_eq!(f64::from(OPACITY_DEFAULT) % OPACITY_STEP, 0.);
    }

    #[test]
    fn the_thumbnail_is_the_whole_picture_in_its_proportions() {
        let tall = PaintImage::new(330, 520, [233, 228, 212, 255]).unwrap();
        let small = thumbnail(&tall);
        assert_eq!(small.size, [44, 68]);
        assert!(
            small
                .pixels
                .iter()
                .all(|pixel| *pixel == Color32::from_rgb(233, 228, 212))
        );
        // A picture smaller than the square stays as it is.
        let tiny = PaintImage::new(3, 2, [0, 0, 0, 255]).unwrap();
        assert_eq!(thumbnail(&tiny).size, [3, 2]);
        let line = PaintImage::new(2000, 1, [0, 0, 0, 255]).unwrap();
        assert_eq!(thumbnail(&line).size, [68, 1]);
    }

    #[test]
    fn a_file_that_is_no_png_is_refused_as_an_import_refuses_it() {
        let folder = std::env::temp_dir().join(format!("oxy-referencia-{}", new_id()));
        std::fs::create_dir_all(&folder).unwrap();
        let text = folder.join("anotacoes.png");
        std::fs::write(&text, "isto não é uma imagem").unwrap();
        let error = PaintImage::load(&text).unwrap_err();
        assert!(error.starts_with("PNG inválido"), "{error}");
        let missing = PaintImage::load(&folder.join("sumiu.png")).unwrap_err();
        assert!(missing.starts_with("Não foi possível ler"), "{missing}");
        let good = folder.join("frente.png");
        PaintImage::new(4, 2, [10, 20, 30, 255])
            .unwrap()
            .save(&good)
            .unwrap();
        let picture = PaintImage::load(&good).unwrap();
        assert_eq!((picture.width, picture.height), (4, 2));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
