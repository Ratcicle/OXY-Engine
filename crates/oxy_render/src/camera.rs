use glam::{Mat4, Vec3};
use oxy_core::document::{Scene, SceneKind};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Past this pitch Y is nearly the view direction and no longer says which way is up. Above
/// the limits of the editor's orbit and look, so those keep their matrix.
const POLE_PITCH: f32 = 1.56;
/// How close yaw and pitch must be to a ready-made view to be in it, in radians: less than one
/// pixel of the finest look, so any orbit leaves the view.
const VIEW_TOLERANCE: f32 = 1e-4;
/// How far in front of its focus an orthographic view sees, at the least. Without perspective
/// the eye is only a place to measure from: zooming in puts it inside the piece, and what is
/// behind it still shows. Rays start this far out, so it stays modest: a float this large
/// still tells the surfaces of a piece apart.
const ORTHOGRAPHIC_REACH: f32 = 500.;
/// How far past its focus an orthographic view sees, the reach of the perspective far plane.
const ORTHOGRAPHIC_FAR: f32 = 2000.;

/// The six ready-made views of an editor camera, named for where the camera stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CameraView {
    Front,
    Back,
    Right,
    Left,
    Top,
    Bottom,
}

impl CameraView {
    pub const ALL: [Self; 6] = [
        Self::Front,
        Self::Back,
        Self::Right,
        Self::Left,
        Self::Top,
        Self::Bottom,
    ];

    /// Yaw and pitch that put the camera here.
    pub fn angles(self) -> (f32, f32) {
        match self {
            Self::Front => (0., 0.),
            Self::Back => (PI, 0.),
            Self::Right => (FRAC_PI_2, 0.),
            Self::Left => (-FRAC_PI_2, 0.),
            Self::Top => (0., FRAC_PI_2),
            Self::Bottom => (0., -FRAC_PI_2),
        }
    }

    /// From the focus to the camera.
    fn axis(self) -> Vec3 {
        match self {
            Self::Front => Vec3::Z,
            Self::Back => Vec3::NEG_Z,
            Self::Right => Vec3::X,
            Self::Left => Vec3::NEG_X,
            Self::Top => Vec3::Y,
            Self::Bottom => Vec3::NEG_Y,
        }
    }

    /// The directions that run to the right and up on the screen, seen from here.
    pub fn screen_axes(self) -> [Vec3; 2] {
        match self {
            Self::Front => [Vec3::X, Vec3::Y],
            Self::Back => [Vec3::NEG_X, Vec3::Y],
            Self::Right => [Vec3::NEG_Z, Vec3::Y],
            Self::Left => [Vec3::Z, Vec3::Y],
            Self::Top => [Vec3::X, Vec3::NEG_Z],
            Self::Bottom => [Vec3::X, Vec3::Z],
        }
    }
}

fn same_angle(a: f32, b: f32) -> bool {
    let difference = (a - b).rem_euclid(TAU);
    difference.min(TAU - difference) < VIEW_TOLERANCE
}

/// Projection state independent of the editor. Screen measurements are local to the viewport.
#[derive(Clone, Debug)]
pub struct CameraState {
    pub kind: SceneKind,
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    /// Half the visible vertical span in world units.
    pub orthographic_size: f32,
    pub fov: f32,
    /// Editor only: a 3D scene seen without perspective. Game and authored cameras stay false.
    pub orthographic: bool,
    game_view: Option<Mat4>,
    pub hidden: Vec<oxy_core::document::Id>,
    pub worlds: Option<std::sync::Arc<std::collections::HashMap<oxy_core::document::Id, Mat4>>>,
}

impl CameraState {
    pub fn for_scene(scene: &Scene) -> Self {
        let mut camera = Self {
            kind: scene.kind,
            target: Vec3::new(0., 1., 0.),
            yaw: 0.65,
            pitch: 0.35,
            distance: 12.,
            orthographic_size: 7.5,
            fov: 60.,
            orthographic: false,
            game_view: None,
            hidden: Vec::new(),
            worlds: None,
        };
        if scene.kind == SceneKind::TwoD {
            camera.target = Vec3::ZERO;
        }
        camera
    }

    pub fn for_game(scene: &Scene) -> Self {
        let mut result = Self::for_scene(scene);
        if let Some((entity, camera)) = scene
            .entities
            .iter()
            .filter_map(|e| e.camera.as_ref().map(|c| (e, c)))
            .find(|(_, c)| c.active)
            && let Ok(world) = scene.world_matrix(&entity.id)
        {
            // Scaling the parent must not distort the optical projection.
            let (_, rotation, position) = world.to_scale_rotation_translation();
            result.game_view = Some(Mat4::from_rotation_translation(rotation, position).inverse());
            result.target = position;
            result.orthographic_size = camera.orthographic_size.max(0.05);
            result.fov = camera.fov.clamp(10., 150.);
        }
        result
    }

    pub fn for_runtime(runtime: &oxy_core::runtime::Runtime) -> Self {
        let mut result = Self::for_game(runtime.scene());
        result.worlds = runtime.presentation_worlds();
        if let Some(pose) = runtime.game_camera_pose() {
            result.game_view =
                Some(Mat4::from_rotation_translation(pose.rotation, pose.position).inverse());
            result.target = pose.position;
            result.fov = pose.fov;
            result.hidden = pose.hidden;
        }
        result
    }
    pub fn from_pose(scene: &Scene, pose: &oxy_core::character::GameCameraPose) -> Self {
        let mut result = Self::for_scene(scene);
        result.game_view =
            Some(Mat4::from_rotation_translation(pose.rotation, pose.position).inverse());
        result.target = pose.position;
        result.fov = pose.fov;
        result.hidden = pose.hidden.clone();
        result
    }
    pub fn scene_view<'a>(&self, scene: &'a Scene) -> oxy_core::scene_view::SceneView<'a> {
        if let Some(worlds) = &self.worlds {
            oxy_core::scene_view::SceneView::with_worlds(scene, worlds.clone())
        } else {
            oxy_core::scene_view::SceneView::new(scene)
        }
    }

    pub fn eye(&self) -> Vec3 {
        if let Some(view) = self.game_view {
            return view.inverse().transform_point3(Vec3::ZERO);
        }
        if self.kind == SceneKind::TwoD {
            return self.target + Vec3::Z * 100.;
        }
        self.target + self.to_eye() * self.distance
    }

    /// From the focus to the eye, one unit long.
    fn to_eye(&self) -> Vec3 {
        // Exact in a ready-made orthographic view: sin(PI) is not 0 in f32, and a side face
        // seen edge-on would keep a sliver of screen area for the selection to find.
        if self.orthographic
            && let Some(view) = self.current_view()
        {
            return view.axis();
        }
        Vec3::new(
            self.pitch.cos() * self.yaw.sin(),
            self.pitch.sin(),
            self.pitch.cos() * self.yaw.cos(),
        )
    }

    pub fn view(&self) -> Mat4 {
        self.game_view
            .unwrap_or_else(|| Mat4::look_at_rh(self.eye(), self.target, self.up()))
    }

    /// Straight above or below the focus Y is the view direction itself; there up is where it
    /// was pointing on the way to the pole.
    fn up(&self) -> Vec3 {
        if self.kind == SceneKind::ThreeD && self.pitch.abs() > POLE_PITCH {
            Vec3::new(self.yaw.sin(), 0., self.yaw.cos()) * -self.pitch.signum()
        } else {
            Vec3::Y
        }
    }

    pub fn matrix(&self, size: [u32; 2]) -> Mat4 {
        self.projection(size) * self.view()
    }

    /// Orthographic for 2D scenes, for captures from above or from the side and for a 3D scene
    /// with [`Self::orthographic`] on, perspective otherwise.
    pub fn projection(&self, size: [u32; 2]) -> Mat4 {
        let aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
        if self.kind == SceneKind::TwoD {
            let half = self.orthographic_size;
            Mat4::orthographic_rh(-half * aspect, half * aspect, -half, half, -1000., 1000.)
        } else if self.orthographic {
            let half = self.orthographic_half_height();
            let reach = self.orthographic_reach();
            Mat4::orthographic_rh(
                -half * aspect,
                half * aspect,
                -half,
                half,
                self.distance - reach,
                self.distance + ORTHOGRAPHIC_FAR,
            )
        } else {
            Mat4::perspective_rh(
                self.fov.to_radians(),
                aspect,
                oxy_core::character::CAMERA_NEAR,
                2000.,
            )
        }
    }

    /// Whether this camera looks along one direction, with no perspective.
    pub fn is_orthographic(&self) -> bool {
        self.kind == SceneKind::TwoD || self.orthographic
    }

    /// A 3D scene seen without perspective. Its kind stays 3D: picking, the 3D pipeline and the
    /// layers go by the kind.
    pub fn orthographic_3d(&self) -> bool {
        self.kind == SceneKind::ThreeD && self.orthographic
    }

    /// Half the visible height of a 3D orthographic view: what perspective shows at the focus,
    /// so toggling the projection keeps the framing and zoom and pan work the same.
    pub fn orthographic_half_height(&self) -> f32 {
        self.distance * (self.fov.to_radians() * 0.5).tan()
    }

    /// How far the near plane of a 3D orthographic view is in front of the focus, where its
    /// rays start. Zoomed out it follows the eye, which then is the farther away.
    fn orthographic_reach(&self) -> f32 {
        (self.distance * 2.).max(ORTHOGRAPHIC_REACH)
    }

    /// Whether a world axis is as good as along this orthographic view: a drag on it would change
    /// nothing on the screen. Its angle says so; how long it looks is only the zoom and the scale
    /// of its parent, and an axis across the view stays a handle however short it gets.
    pub fn along_orthographic_view(&self, axis: Vec3) -> bool {
        self.orthographic_3d() && axis.normalize_or_zero().dot(self.forward()).abs() > 0.999
    }

    /// Which way a world axis runs on the screen of a 3D orthographic view, one unit long and with
    /// y down. Read from the view, because the ends of a very short axis round to the same pixel.
    pub fn orthographic_axis_direction(&self, axis: Vec3) -> Option<[f32; 2]> {
        if !self.orthographic_3d() {
            return None;
        }
        let seen = self
            .view()
            .transform_vector3(axis)
            .truncate()
            .try_normalize()?;
        Some([seen.x, -seen.y])
    }

    /// Puts the camera in a ready-made view, without perspective.
    pub fn apply_view(&mut self, view: CameraView) {
        (self.yaw, self.pitch) = view.angles();
        self.orthographic = true;
        self.game_view = None;
    }

    /// The ready-made view the camera is exactly in, read from its angles: orbiting leaves the
    /// view by itself, with nothing to keep in step.
    pub fn current_view(&self) -> Option<CameraView> {
        if self.kind != SceneKind::ThreeD || self.game_view.is_some() {
            return None;
        }
        CameraView::ALL.into_iter().find(|view| {
            let (yaw, pitch) = view.angles();
            same_angle(self.yaw, yaw) && same_angle(self.pitch, pitch)
        })
    }

    pub fn ray(&self, size: [u32; 2], pixel: [f32; 2]) -> (Vec3, Vec3) {
        let x = pixel[0] / size[0].max(1) as f32 * 2. - 1.;
        let y = 1. - pixel[1] / size[1].max(1) as f32 * 2.;
        if let Some(ray) = self.orthographic_ray(size, x, y) {
            return ray;
        }
        let inverse = self.matrix(size).inverse();
        let near = inverse.project_point3(Vec3::new(x, y, 0.));
        let far = inverse.project_point3(Vec3::new(x, y, 1.));
        (near, (far - near).normalize_or_zero())
    }

    /// Ray of a 3D orthographic view through a point in normalized device coordinates, from
    /// the near plane: everything the view shows is ahead of it. Built from the axes, because
    /// inverting a matrix that spans the whole depth range would lose the precision.
    pub fn orthographic_ray(&self, size: [u32; 2], x: f32, y: f32) -> Option<(Vec3, Vec3)> {
        if !self.orthographic_3d() {
            return None;
        }
        let view = self.view();
        let right = view.row(0).truncate();
        let up = view.row(1).truncate();
        let back = view.row(2).truncate();
        let half = self.orthographic_half_height();
        let aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
        let origin = self.target
            + right * (x * half * aspect)
            + up * (y * half)
            + back * self.orthographic_reach();
        Some((origin, -back))
    }

    /// How far along its ray a point at this normalized depth is, in a 3D orthographic view.
    pub fn orthographic_depth(&self, ndc_z: f32) -> Option<f32> {
        self.orthographic_3d()
            .then(|| ndc_z * (self.orthographic_reach() + ORTHOGRAPHIC_FAR))
    }

    /// How much nearer than `depth`, measured along a [`Self::ray`], a hit may be and still be
    /// the same surface.
    pub fn ray_tolerance(&self, depth: f32) -> f32 {
        if !self.orthographic_3d() {
            return 0.0001 * (1. + depth.abs());
        }
        // The ray starts far behind the eye. That head start says nothing about the surface,
        // only about what rounding costs that far out.
        let from_eye = depth - (self.orthographic_reach() - self.distance);
        0.0001 * (1. + from_eye.abs()) + depth.abs() * 1e-6
    }

    pub fn world_to_screen(&self, position: Vec3, size: [u32; 2]) -> Option<[f32; 2]> {
        let clip = self.matrix(size) * position.extend(1.);
        if clip.w <= 0. {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if !(0.0..=1.0).contains(&ndc.z) {
            return None;
        }
        Some([
            (ndc.x * 0.5 + 0.5) * size[0] as f32,
            (0.5 - ndc.y * 0.5) * size[1] as f32,
        ])
    }

    pub fn navigate_2d(&mut self, delta: [f32; 2], scroll: f32, size: [u32; 2]) {
        self.pan(delta, size);
        self.zoom(scroll);
    }

    pub fn orbit(&mut self, delta: [f32; 2]) {
        self.game_view = None;
        self.yaw -= delta[0] * 0.008;
        self.pitch = (self.pitch + delta[1] * 0.008).clamp(-1.5, 1.5);
    }

    /// Optical forward/right, including pitch; no projection onto the ground plane.
    pub fn forward(&self) -> Vec3 {
        self.view()
            .inverse()
            .transform_vector3(-Vec3::Z)
            .normalize_or_zero()
    }

    pub fn right(&self) -> Vec3 {
        self.view()
            .inverse()
            .transform_vector3(Vec3::X)
            .normalize_or_zero()
    }

    /// Editor look: retain the eye while rotating the direction, rather than orbiting a focus.
    /// Delta is unscaled mouse motion (physical pixels for the absolute-pointer fallback).
    pub fn look_from_eye(&mut self, delta: [f32; 2], sensitivity: f32) {
        if self.kind != SceneKind::ThreeD || self.game_view.is_some() || delta == [0., 0.] {
            return;
        }
        let eye = self.eye();
        self.yaw = (self.yaw - delta[0] * sensitivity).rem_euclid(std::f32::consts::TAU);
        // The Top and Base views sit past the limit: the first pixel must not snap them to it.
        let limit = self.pitch.abs().max(1.55);
        self.pitch = (self.pitch + delta[1] * sensitivity).clamp(-limit, limit);
        let offset = self.eye() - self.target;
        self.target = eye - offset;
    }

    /// Translate an editor view in metres, independent of orbit distance and game time.
    pub fn move_in_view(&mut self, lateral: f32, forward: f32, speed: f32, dt: f32) {
        self.move_in_view_vertical(lateral, forward, 0., speed, dt);
    }
    pub fn move_in_view_vertical(
        &mut self,
        lateral: f32,
        forward: f32,
        vertical: f32,
        speed: f32,
        dt: f32,
    ) {
        if self.kind != SceneKind::ThreeD
            || self.game_view.is_some()
            || !dt.is_finite()
            || (lateral == 0. && forward == 0. && vertical == 0.)
        {
            return;
        }
        let along = self.forward();
        let direction = self.right() * lateral + along * forward + Vec3::Y * vertical;
        let step = direction.clamp_length_max(1.) * speed * dt.clamp(0., 0.05);
        if self.orthographic_3d() {
            // Along the view the image would not change while the focus drifted away unseen.
            // Going forward closes in, which is what the same keys look like in perspective.
            let closer = step.dot(along);
            self.target += step - along * closer;
            self.distance = (self.distance - closer).clamp(0.1, 1000.);
        } else {
            self.target += step;
        }
    }

    pub fn pan(&mut self, delta: [f32; 2], size: [u32; 2]) {
        self.game_view = None;
        let half = if self.kind == SceneKind::TwoD {
            self.orthographic_size
        } else {
            self.orthographic_half_height()
        };
        let scale = 2. * half / size[1].max(1) as f32;
        let inverse = self.view().inverse();
        self.target += inverse.transform_vector3(Vec3::X) * -delta[0] * scale
            + inverse.transform_vector3(Vec3::Y) * delta[1] * scale;
    }

    pub fn zoom(&mut self, scroll: f32) {
        self.game_view = None;
        let factor = (-scroll * 0.002).exp();
        self.distance = (self.distance * factor).clamp(0.1, 1000.);
        self.orthographic_size = (self.orthographic_size * factor).clamp(0.05, 1000.);
    }

    pub fn focus(&mut self, target: Vec3) {
        self.game_view = None;
        self.target = target;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_movement_follows_full_view_and_normalizes_diagonals() {
        let base = CameraState::for_scene(&Scene::new("Vista", SceneKind::ThreeD));
        for (x, z) in [(0., 1.), (0., -1.), (1., 0.), (-1., 0.), (1., 1.)] {
            let mut camera = base.clone();
            let expected = (base.forward() * z + base.right() * x).normalize() * 0.4;
            camera.move_in_view(x, z, 8., 0.05);
            assert!((camera.eye() - base.eye()).abs_diff_eq(expected, 1e-5));
        }
        for (pitch, sign) in [(-0.8, 1.), (0.8, -1.)] {
            let mut camera = base.clone();
            camera.pitch = pitch;
            let eye = camera.eye();
            camera.move_in_view(0., 1., 8., 0.05);
            assert!((camera.eye().y - eye.y) * sign > 0.1);
        }
    }
    #[test]
    fn editor_time_and_look_preserve_speed_eye_and_focus_distance() {
        let base = CameraState::for_scene(&Scene::new("Vista", SceneKind::ThreeD));
        for fps in [30, 144] {
            let mut camera = base.clone();
            for _ in 0..fps {
                camera.move_in_view(1., 1., 8., 1. / fps as f32);
            }
            assert!(((camera.eye() - base.eye()).length() - 8.).abs() < 0.001);
        }
        let mut camera = base.clone();
        camera.move_in_view(0., 1., 8., 8.);
        assert!(((camera.eye() - base.eye()).length() - 0.4).abs() < 0.0001);
        let eye = camera.eye();
        camera.look_from_eye([80., -70.], 0.003);
        assert!(camera.eye().abs_diff_eq(eye, 1e-5));
        assert_eq!(camera.distance, base.distance);
        assert_eq!(camera.fov, base.fov);
        assert!(!camera.forward().abs_diff_eq(base.forward(), 0.01));
        for distance in [1., 200.] {
            let mut camera = base.clone();
            camera.distance = distance;
            let start = camera.eye();
            camera.move_in_view(0., 1., 8., 0.05);
            assert!(((camera.eye() - start).length() - 0.4).abs() < 0.0001);
        }
    }
    #[test]
    fn going_along_an_orthographic_view_closes_in_and_keeps_the_focus() {
        let mut base = CameraState::for_scene(&Scene::new("Vista", SceneKind::ThreeD));
        base.apply_view(CameraView::Front);
        let mut camera = base.clone();
        camera.move_in_view(0., 1., 8., 0.05);
        assert_eq!(camera.target, base.target);
        assert!((camera.distance - (base.distance - 0.4)).abs() < 1e-5);
        camera.move_in_view(0., -1., 8., 0.05);
        assert!((camera.distance - base.distance).abs() < 1e-5);

        let mut camera = base.clone();
        camera.move_in_view_vertical(1., 0., 1., 8., 0.05);
        assert_eq!(camera.distance, base.distance, "both show on the screen");
        assert!((camera.target - base.target).length() > 0.3);

        // From above, up is along the view too.
        let mut camera = base.clone();
        camera.apply_view(CameraView::Top);
        camera.move_in_view_vertical(0., 0., 1., 8., 0.05);
        assert_eq!(camera.target, base.target);
        assert!(camera.distance > base.distance, "rising backs away");

        camera.distance = 0.2;
        for _ in 0..10 {
            camera.move_in_view_vertical(0., 0., -1., 8., 0.05);
        }
        assert_eq!(camera.distance, 0.1, "the same limit as the wheel");
    }
    #[test]
    fn free_navigation_refuses_2d_and_authored_game_views() {
        for kind in [SceneKind::TwoD, SceneKind::ThreeD] {
            let mut scene = Scene::new("Vista", kind);
            let mut entity = oxy_core::document::Entity::new("Câmera", None);
            entity.camera = Some(Default::default());
            scene.entities.push(entity);
            let mut camera = CameraState::for_game(&scene);
            let before = camera.matrix([1000, 700]);
            camera.look_from_eye([100., 100.], 0.003);
            camera.move_in_view(1., 1., 10., 1.);
            assert_eq!(before, camera.matrix([1000, 700]));
        }
    }
    #[test]
    fn resized_projection_and_ray_stay_aligned() {
        let scene = Scene::new("Teste", SceneKind::ThreeD);
        let camera = CameraState::for_scene(&scene);
        for size in [[640, 480], [1920, 1080], [300, 900]] {
            let point = Vec3::new(0.3, 0.8, -0.4);
            let screen = camera.world_to_screen(point, size).unwrap();
            let (origin, direction) = camera.ray(size, screen);
            assert!((point - origin).cross(direction).length() < 0.003);
        }
    }
    #[test]
    fn orthographic_scale_is_uniform() {
        let scene = Scene::new("Teste", SceneKind::TwoD);
        let camera = CameraState::for_scene(&scene);
        let size = [1200, 400];
        let a = camera.world_to_screen(Vec3::ZERO, size).unwrap();
        let b = camera.world_to_screen(Vec3::X, size).unwrap();
        let c = camera.world_to_screen(Vec3::Y, size).unwrap();
        assert!(((b[0] - a[0]) - (a[1] - c[1])).abs() < 0.001);
    }

    fn scene_camera() -> CameraState {
        let mut camera = CameraState::for_scene(&Scene::new("Vista", SceneKind::ThreeD));
        camera.target = Vec3::new(2., -1., 3.);
        camera
    }
    const SIZE: [u32; 2] = [1200, 700];

    #[test]
    fn orthographic_keeps_the_framing_at_the_focus() {
        let perspective = scene_camera();
        let mut orthographic = perspective.clone();
        orthographic.orthographic = true;
        let right = perspective.right();
        let up = right.cross(perspective.forward());
        for offset in [Vec3::ZERO, right * 2., up * 1.5, right * -3. + up * 0.5] {
            let point = perspective.target + offset;
            let a = perspective.world_to_screen(point, SIZE).unwrap();
            let b = orthographic.world_to_screen(point, SIZE).unwrap();
            assert!((a[0] - b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05);
        }
        // Zoom and pan measure the same span in both.
        let (mut zoomed, mut flat) = (perspective.clone(), orthographic.clone());
        for camera in [&mut zoomed, &mut flat] {
            camera.zoom(120.);
            camera.pan([40., -25.], SIZE);
        }
        let a = zoomed.world_to_screen(zoomed.target + right, SIZE).unwrap();
        let b = flat.world_to_screen(flat.target + right, SIZE).unwrap();
        assert!((a[0] - b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05);
    }

    #[test]
    fn top_and_bottom_views_have_a_valid_matrix_with_either_projection() {
        for (view, forward, up) in [
            (CameraView::Top, Vec3::NEG_Y, Vec3::NEG_Z),
            (CameraView::Bottom, Vec3::Y, Vec3::Z),
        ] {
            for orthographic in [true, false] {
                let mut camera = scene_camera();
                camera.apply_view(view);
                camera.orthographic = orthographic;
                let matrix = camera.view();
                assert!(matrix.is_finite(), "{view:?}");
                assert!(camera.matrix(SIZE).is_finite(), "{view:?}");
                assert!(camera.forward().abs_diff_eq(forward, 1e-5), "{view:?}");
                assert!(camera.right().abs_diff_eq(Vec3::X, 1e-5), "{view:?}");
                let on_screen = matrix.inverse().transform_vector3(Vec3::Y);
                assert!(on_screen.abs_diff_eq(up, 1e-5), "{view:?}: {on_screen}");
            }
        }
    }

    #[test]
    fn ordinary_pitches_keep_the_view_matrix_they_had() {
        for pitch in [-1.55f32, -1.5, -0.4, 0., 0.35, 1.5, 1.55] {
            let mut camera = scene_camera();
            camera.pitch = pitch;
            let eye = camera.target
                + Vec3::new(
                    pitch.cos() * camera.yaw.sin(),
                    pitch.sin(),
                    pitch.cos() * camera.yaw.cos(),
                ) * camera.distance;
            assert_eq!(camera.view(), Mat4::look_at_rh(eye, camera.target, Vec3::Y));
        }
    }

    #[test]
    fn orthographic_rays_go_through_the_pixel_along_the_view() {
        let mut camera = scene_camera();
        camera.orthographic = true;
        for view in [
            None,
            Some(CameraView::Front),
            Some(CameraView::Back),
            Some(CameraView::Left),
            Some(CameraView::Top),
            Some(CameraView::Bottom),
        ] {
            if let Some(view) = view {
                camera.apply_view(view);
            }
            let (origin, direction) = camera.ray(SIZE, [600., 350.]);
            assert!(direction.abs_diff_eq(camera.forward(), 1e-5), "{view:?}");
            let along = (camera.target - origin).dot(direction);
            assert!(
                (origin + direction * along).abs_diff_eq(camera.target, 1e-3),
                "{view:?}"
            );
            for point in [
                camera.target + Vec3::new(1., 0.5, -0.25),
                camera.target - Vec3::new(2.5, 1.5, 1.),
            ] {
                let pixel = camera.world_to_screen(point, SIZE).unwrap();
                let (origin, direction) = camera.ray(SIZE, pixel);
                assert!(direction.abs_diff_eq(camera.forward(), 1e-5), "{view:?}");
                assert!((point - origin).dot(direction) > 0., "{view:?}");
                assert!(
                    (point - origin).cross(direction).length() < 2e-3,
                    "{view:?}"
                );
            }
        }
    }

    #[test]
    fn zooming_in_keeps_what_is_behind_the_eye_and_it_can_be_picked() {
        let mut camera = scene_camera();
        camera.apply_view(CameraView::Front);
        camera.distance = 0.5;
        let near_the_viewer = camera.target + Vec3::new(0.1, 0.1, 40.);
        let pixel = camera.world_to_screen(near_the_viewer, SIZE).unwrap();
        let (origin, direction) = camera.ray(SIZE, pixel);
        let depth = (near_the_viewer - origin).dot(direction);
        assert!(depth > 0.);
        let clip = camera.matrix(SIZE) * near_the_viewer.extend(1.);
        let along = camera.orthographic_depth(clip.z / clip.w).unwrap();
        assert!((along - depth).abs() < 1e-2, "{along} {depth}");
        camera.orthographic = false;
        assert!(camera.world_to_screen(near_the_viewer, SIZE).is_none());
    }

    #[test]
    fn orthographic_occlusion_is_as_precise_as_perspective() {
        let perspective = scene_camera();
        let mut orthographic = perspective.clone();
        orthographic.orthographic = true;
        let (origin, direction) = orthographic.ray(SIZE, [600., 350.]);
        let depth = (orthographic.target - origin).dot(direction);
        // A long way from the start of the ray, and still judged from the eye.
        assert!(depth > 499.);
        let expected = 0.0001 * (1. + perspective.distance);
        let tolerance = orthographic.ray_tolerance(depth);
        assert!(tolerance < expected * 1.5, "{tolerance}");
        // And never under what the float can tell apart that far out.
        assert!(tolerance > depth * f32::EPSILON * 2., "{tolerance}");
        assert_eq!(perspective.ray_tolerance(12.), 0.0001 * (1. + 12.));
    }

    #[test]
    fn a_ready_made_view_is_exact_and_read_back_from_the_angles() {
        let mut camera = scene_camera();
        assert_eq!(camera.current_view(), None);
        for view in CameraView::ALL {
            camera.apply_view(view);
            assert!(camera.orthographic, "{view:?}");
            assert_eq!(camera.current_view(), Some(view));
            // Exact: no rounding left in the axis it looks along.
            assert_eq!(camera.view().row(2).truncate(), view.axis(), "{view:?}");
            let (yaw, pitch) = view.angles();
            camera.yaw = yaw + TAU;
            camera.pitch = pitch;
            assert_eq!(camera.current_view(), Some(view), "a full turn");
            camera.orbit([1., 0.]);
            if pitch != 0. {
                assert_eq!(camera.pitch.abs(), 1.5, "{view:?}");
            }
            assert_eq!(camera.current_view(), None, "{view:?}");
        }
        // The view is the angles: the projection does not take part.
        camera.apply_view(CameraView::Front);
        camera.orthographic = false;
        assert_eq!(camera.current_view(), Some(CameraView::Front));
    }

    #[test]
    fn the_screen_axes_of_a_view_are_where_its_camera_draws_right_and_up() {
        let mut camera = scene_camera();
        for view in CameraView::ALL {
            let [right, up] = view.screen_axes();
            for orthographic in [true, false] {
                camera.apply_view(view);
                camera.orthographic = orthographic;
                let seen = camera.view();
                assert!(
                    seen.row(0).truncate().abs_diff_eq(right, 1e-5)
                        && seen.row(1).truncate().abs_diff_eq(up, 1e-5),
                    "{view:?}, orthographic {orthographic}"
                );
            }
            // Across the view: neither goes into the screen.
            assert_eq!(right.dot(view.axis()), 0., "{view:?}");
            assert_eq!(up.dot(view.axis()), 0., "{view:?}");
        }
    }

    #[test]
    fn looking_around_from_the_top_or_the_base_does_not_jump() {
        for view in [CameraView::Top, CameraView::Bottom] {
            let mut camera = scene_camera();
            camera.apply_view(view);
            let (_, pitch) = view.angles();
            let target = camera.target;
            camera.look_from_eye([1., 0.], 0.003);
            assert_eq!(camera.pitch, pitch, "{view:?}");
            assert!(camera.target.abs_diff_eq(target, 1e-4), "{view:?}");
            // Past the pole it goes nowhere; back from it, it follows the mouse.
            camera.look_from_eye([0., pitch.signum() * 40.], 0.003);
            assert_eq!(camera.pitch, pitch, "{view:?}");
            camera.look_from_eye([0., -pitch.signum()], 0.003);
            assert!(
                (camera.pitch.abs() - (pitch.abs() - 0.003)).abs() < 1e-5,
                "{view:?}"
            );
        }
        // From inside the limit it is the limit it always was.
        let mut camera = scene_camera();
        camera.pitch = 1.5;
        camera.look_from_eye([0., 1000.], 0.003);
        assert_eq!(camera.pitch, 1.55);
    }

    #[test]
    fn an_axis_nudged_off_an_orthographic_view_is_still_along_it() {
        const SQUARE: [u32; 2] = [600, 600];
        let seen = |camera: &CameraState, axis: Vec3| {
            let origin = camera.world_to_screen(camera.target, SQUARE).unwrap();
            let end = camera
                .world_to_screen(camera.target + axis, SQUARE)
                .unwrap();
            (end[0] - origin[0]).hypot(end[1] - origin[1])
        };
        let along = |camera: &CameraState, axis: Vec3| camera.along_orthographic_view(axis);
        let mut camera = scene_camera();
        camera.apply_view(CameraView::Front);
        assert!(along(&camera, Vec3::Z));
        camera.look_from_eye([1., 0.], 0.003);
        assert!(seen(&camera, Vec3::Z) > 0.1, "it does show a little");
        assert!(along(&camera, Vec3::Z));
        assert!(!along(&camera, Vec3::X) && !along(&camera, Vec3::Y));
        // Zoomed in, the same nudge is over a pixel long and still goes nowhere the eye can see.
        camera.distance = 1.;
        assert!(seen(&camera, Vec3::Z) > 1.);
        assert!(along(&camera, Vec3::Z));
        // Zoomed out, the same nudge is along it too, and a real angle is not, under a pixel long.
        camera.distance = 1000.;
        assert!(along(&camera, Vec3::Z));
        camera.yaw = 0.1;
        assert!(seen(&camera, Vec3::Z) < 1.);
        assert!(!along(&camera, Vec3::Z));
        // An axis across the view is a handle at any zoom, however short its parent makes it.
        assert!(seen(&camera, Vec3::X) < 1.);
        assert!(!along(&camera, Vec3::X));
        camera.distance = 12.;
        assert!(seen(&camera, Vec3::X * 0.01) < 1.);
        assert!(!along(&camera, Vec3::X * 0.01));
        // A real angle is a real handle, whatever the parent scales the axis to.
        camera.yaw = 0.2;
        assert!(!along(&camera, Vec3::Z) && !along(&camera, Vec3::Z * 40.));
        // With perspective the piece shows the drag by growing and shrinking.
        camera.yaw = 0.;
        camera.orthographic = false;
        assert!(!camera.along_orthographic_view(Vec3::Z));
    }

    #[test]
    fn an_axis_across_an_orthographic_view_says_which_way_it_runs_at_any_length() {
        let mut camera = scene_camera();
        camera.apply_view(CameraView::Front);
        for scale in [1000., 1., 0.01, 1e-6] {
            let [x, y] = camera.orthographic_axis_direction(Vec3::X * scale).unwrap();
            assert!((x - 1.).abs() < 1e-5 && y.abs() < 1e-5, "{scale}");
            let [x, y] = camera.orthographic_axis_direction(Vec3::Y * scale).unwrap();
            assert!(x.abs() < 1e-5 && (y + 1.).abs() < 1e-5, "{scale}");
        }
        assert_eq!(camera.orthographic_axis_direction(Vec3::Z), None);
        camera.orthographic = false;
        assert_eq!(camera.orthographic_axis_direction(Vec3::X), None);
    }

    #[test]
    fn applying_a_view_takes_over_from_a_game_camera() {
        let mut scene = Scene::new("Vista", SceneKind::ThreeD);
        let mut entity = oxy_core::document::Entity::new("Câmera", None);
        entity.camera = Some(Default::default());
        scene.entities.push(entity);
        let mut camera = CameraState::for_game(&scene);
        assert_eq!(camera.current_view(), None);
        assert!(!camera.is_orthographic());
        camera.apply_view(CameraView::Right);
        assert_eq!(camera.current_view(), Some(CameraView::Right));
        assert!(camera.forward().abs_diff_eq(Vec3::NEG_X, 1e-5));
    }

    #[test]
    fn a_2d_camera_is_what_it_was() {
        let scene = Scene::new("Vista", SceneKind::TwoD);
        let camera = CameraState::for_scene(&scene);
        assert!(camera.is_orthographic());
        assert!(!camera.orthographic_3d());
        assert_eq!(camera.current_view(), None);
        let half = camera.orthographic_size;
        let aspect = SIZE[0] as f32 / SIZE[1] as f32;
        assert_eq!(
            camera.matrix(SIZE),
            Mat4::orthographic_rh(-half * aspect, half * aspect, -half, half, -1000., 1000.)
                * Mat4::look_at_rh(camera.target + Vec3::Z * 100., camera.target, Vec3::Y)
        );
        // Not even the flag and a view change it.
        let mut flagged = camera.clone();
        flagged.apply_view(CameraView::Top);
        assert_eq!(flagged.matrix(SIZE), camera.matrix(SIZE));
        assert_eq!(flagged.eye(), camera.eye());
        assert_eq!(flagged.ray(SIZE, [10., 20.]), camera.ray(SIZE, [10., 20.]));
        assert_eq!(flagged.current_view(), None);
        assert_eq!(flagged.orthographic_ray(SIZE, 0., 0.), None);
        assert_eq!(flagged.ray_tolerance(700.), 0.0001 * (1. + 700.));
    }
}
