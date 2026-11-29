//! The six ready-made views of a camera, shared by the renderer, the editor and the agent
//! commands that place things on screen-aligned planes.
use glam::Vec3;
use std::f32::consts::{FRAC_PI_2, PI};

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
    pub fn axis(self) -> Vec3 {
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

    /// The English name agents use for this view ("front", "top", …).
    pub fn name(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Back => "back",
            Self::Right => "right",
            Self::Left => "left",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }

    /// The view an agent names, if any.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|view| view.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_axes_are_a_right_handed_frame_facing_the_camera() {
        for view in CameraView::ALL {
            let [right, up] = view.screen_axes();
            assert_eq!(right.cross(up), view.axis(), "{view:?}");
            assert_eq!(right.dot(view.axis()), 0., "{view:?}");
            assert_eq!(up.dot(view.axis()), 0., "{view:?}");
        }
    }

    #[test]
    fn names_round_trip() {
        for view in CameraView::ALL {
            assert_eq!(CameraView::from_name(view.name()), Some(view));
        }
        assert_eq!(CameraView::from_name("Front"), None);
    }
}
